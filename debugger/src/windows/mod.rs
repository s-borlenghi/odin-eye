//! The thread that controls the program. It waits for what Windows reports, and for questions.
//!
//! A breakpoint is an instruction (`int3`) that is written over another one for a while. To go on
//! from there, the old byte is put back, one step is done while all other threads wait, and the
//! breakpoint is written again.

mod process;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use iced_x86::FlowControl;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::Debug::*;

use crate::condition::Condition;
use crate::frames::{Memory, find_frames, instruction_at};
use crate::search::Search;
use crate::{
    Access, Event, MOST_WATCHED, Move, Question, Registers, Shared, Snapshot, Start, State, Watch,
    Why,
};
pub use process::processes;
use process::{BREAK, Started, Target, close, end, go_on, next_event, path_of};

/// How long to wait for the program before looking for questions.
const WAIT: u32 = 15;
/// A thread that was just stopped can still be on its way to report something.
const LAST_EVENTS: u32 = 2;
/// A thread that is just beginning gets its registers from Windows, and forgets what it watches.
/// After this time it has begun, and is told again.
const YOUNG: Duration = Duration::from_millis(30);
/// How often a held value is written again.
const HOLD: Duration = Duration::from_millis(20);
const MOST_HELD: usize = 1000;
const MOST_EVENTS: usize = 500;
const LONGEST_TEXT: usize = 2000;
const ONE_STEP: u64 = 1 << 8;
/// Errors with this bit are not from the system: they are how languages such as C++ and C# tell
/// that something went wrong. The program nearly always handles them.
const OWN_ERROR: u32 = 1 << 29;
const BREAK_32: u32 = STATUS_WX86_BREAKPOINT as u32;
const STEP_32: u32 = STATUS_WX86_SINGLE_STEP as u32;
const BREAK_64: u32 = EXCEPTION_BREAKPOINT as u32;
const STEP_64: u32 = EXCEPTION_SINGLE_STEP as u32;
/// Windows uses it to tell the name of a thread, and for texts.
const THREAD_NAME: u32 = 0x406D_1388;
const TEXTS: [u32; 2] = [
    DBG_PRINTEXCEPTION_C as u32,
    DBG_PRINTEXCEPTION_WIDE_C as u32,
];

/// A place where the program stops once.
struct Goal {
    address: u64,
    /// Only this thread, and only if the function that wanted it goes on, not one that it called.
    only: Option<(u32, u64)>,
    why: Why,
}

/// One instruction that is done alone.
struct Stepping {
    thread: u32,
    /// The address of the instruction.
    start: u64,
    /// The breakpoint that it starts from. All other threads wait meanwhile.
    from: Option<u64>,
    /// The program goes on after it.
    goes_on: bool,
}

/// What is known about a breakpoint of the user.
#[derive(Default)]
struct Breakpoint {
    condition: Option<Condition>,
    /// How often the program came here.
    hits: u64,
}

/// How the program stands still.
enum Held {
    /// Windows waits for an answer about an event.
    Event { id: (u32, u32), is_handled: bool },
    /// The threads were stopped because the user wanted it.
    Threads,
}

struct Work {
    target: Target,
    started: Started,
    shared: Arc<Shared>,
    is_hidden: bool,
    base: u64,
    /// Those of the user. They are only written into memory while the program is there.
    breakpoints: BTreeMap<u64, Breakpoint>,
    /// The place of each one in the processor stays the same.
    watches: [Option<Watch>; MOST_WATCHED],
    /// The values there before the program went on.
    seen: [u64; MOST_WATCHED],
    /// A report about a place can come after nobody watches it any more.
    has_watched: bool,
    /// When the threads were told what to watch, until they are told again.
    told: Option<Instant>,
    goals: Vec<Goal>,
    stepping: Option<Stepping>,
    held: Option<Held>,
    /// Threads whose single step was given up. Windows may still report it.
    given_up: BTreeSet<u32>,
    /// The thread that stopped last.
    thread: u32,
    shown: u32,
    /// Windows has loaded everything that the program needs.
    is_ready: bool,
    /// The 32-bit half of Windows stops the program once more.
    stops_again: bool,
    /// What Windows keeps about the first thread.
    block: u64,
    /// It ends because the user wanted it.
    is_stopping: bool,
    events: Vec<Event>,
    ended: Option<u32>,
    /// The program ran before the debugger came.
    is_joined: bool,
    /// The debugger is about to leave it. Nothing stops any more.
    is_leaving: bool,
    is_left: bool,
    search: Option<Search>,
    /// The places that keep their value.
    keeps: BTreeMap<u64, Vec<u8>>,
    kept: Instant,
}

/// Starts the program and works for it until it ends. The answer is given when it is started.
pub fn work(
    start: Start,
    questions: Receiver<Question>,
    answer: Sender<Result<Arc<Shared>, String>>,
) {
    let started = match start
        .joined
        .map_or_else(|| process::start(&start), process::join)
    {
        Ok(started) => started,
        Err(problem) => {
            let _ = answer.send(Err(problem));
            return;
        }
    };
    let target = Target::new(started.process.0);
    let shared = Arc::new(Shared {
        now: Mutex::new(Snapshot {
            state: State::Running,
            version: 0,
            process: started.id,
            is_64_bit: target.is_64_bit,
            base: 0,
            modules: Vec::new(),
            threads: Vec::new(),
            thread: 0,
            registers: Registers::default(),
            frames: Vec::new(),
            breakpoints: Vec::new(),
            watched: Vec::new(),
            held: Vec::new(),
            events: Vec::new(),
        }),
        has_changed: Condvar::new(),
    });
    let _ = answer.send(Ok(shared.clone()));
    let mut work = Work {
        target,
        started,
        shared,
        is_hidden: start.is_hidden,
        base: 0,
        breakpoints: BTreeMap::new(),
        watches: [None; MOST_WATCHED],
        seen: [0; MOST_WATCHED],
        has_watched: false,
        told: None,
        goals: Vec::new(),
        stepping: None,
        held: None,
        given_up: BTreeSet::new(),
        thread: 0,
        shown: 0,
        is_ready: false,
        stops_again: false,
        block: 0,
        is_stopping: false,
        events: Vec::new(),
        ended: None,
        is_joined: start.joined.is_some(),
        is_leaving: false,
        is_left: false,
        search: None,
        keeps: BTreeMap::new(),
        kept: Instant::now(),
    };
    work.run(&questions);
}

impl Work {
    fn run(&mut self, questions: &Receiver<Question>) {
        while self.ended.is_none() && !self.is_left {
            if self.held.is_some() {
                // Without anybody who asks, the program must end too.
                let question = questions.recv().unwrap_or(Question::Leave);
                self.answer(question);
                continue;
            }
            match questions.try_recv() {
                Ok(question) => self.answer(question),
                Err(TryRecvError::Disconnected) => self.leave(),
                Err(TryRecvError::Empty) => {}
            }
            if self.held.is_none()
                && !self.is_left
                && let Some(event) = next_event(WAIT)
            {
                self.handle(&event);
            }
            if self.held.is_none() && self.told.is_some_and(|told| told.elapsed() >= YOUNG) {
                self.tell_watches();
                self.told = None;
            }
            if !self.keeps.is_empty() && self.kept.elapsed() >= HOLD && self.ended.is_none() {
                for (&address, bytes) in &self.keeps {
                    self.target.hold_value(address, bytes);
                }
                self.kept = Instant::now();
            }
        }
        // What is known stays there to be read. Questions about memory have no answer any more.
    }

    fn answer(&mut self, question: Question) {
        match question {
            Question::Go(how) => self.go(how),
            Question::Pause => self.stop_threads(),
            Question::Stop => self.stop(),
            Question::Leave => self.leave(),
            Question::Breakpoint { address, is_on } => {
                if is_on {
                    self.breakpoints.entry(address).or_default();
                    if self.is_ready && !self.target.patch(address) {
                        self.breakpoints.remove(&address);
                    }
                } else {
                    self.breakpoints.remove(&address);
                    if !self.goals.iter().any(|goal| goal.address == address) {
                        self.target.unpatch(address);
                    }
                }
                self.show();
            }
            Question::Condition { address, condition } => {
                if let Some(breakpoint) = self.breakpoints.get_mut(&address) {
                    *breakpoint = Breakpoint { condition, hits: 0 };
                }
            }
            Question::Watch { watch, is_on } => {
                self.change_watch(watch, is_on);
                self.show();
            }
            Question::Thread(id) => {
                if self.held.is_some() && self.target.threads.contains_key(&id) {
                    self.shown = id;
                    self.show();
                }
            }
            Question::Register { place, value } => {
                if self.held.is_some()
                    && let Some(mut registers) = self.target.registers(self.shown)
                {
                    match registers.general.get_mut(place) {
                        Some(register) => *register = value,
                        None => registers.next = value,
                    }
                    self.target.set_registers(self.shown, &registers);
                    // Whoever repairs something wants the program to go on as if nothing was wrong.
                    if let Some(Held::Event { is_handled, .. }) = &mut self.held {
                        *is_handled = true;
                    }
                    self.show();
                }
            }
            Question::Write {
                address,
                bytes,
                answer,
            } => {
                let is_written = self.target.write(address, &bytes);
                self.look_at_watches();
                self.show();
                let _ = answer.send(is_written);
            }
            Question::Read {
                address,
                size,
                answer,
            } => {
                let _ = answer.send(self.target.read_most(address, size));
            }
            Question::Search {
                kind,
                wanted,
                answer,
            } => {
                match (kind, &mut self.search) {
                    (Some(kind), search) => {
                        // The old one first: both together could take too much memory.
                        *search = None;
                        let areas = self.target.changeable();
                        *search = Some(Search::new(&self.target, &areas, kind, &wanted));
                    }
                    (None, Some(search)) => search.again(&self.target, &wanted),
                    (None, None) => {}
                }
                let found = self.search.as_ref().map(Search::found);
                let _ = answer.send(found.unwrap_or_default());
            }
            Question::Matches { most, answer } => {
                let search = self.search.as_ref();
                let found = search.map(|search| search.first(&self.target, most));
                let _ = answer.send(found.unwrap_or_default());
            }
            Question::Hold { address, bytes } => {
                match bytes {
                    Some(bytes) if self.keeps.len() < MOST_HELD => {
                        self.target.hold_value(address, &bytes);
                        self.keeps.insert(address, bytes);
                    }
                    Some(_) => {}
                    None => {
                        self.keeps.remove(&address);
                    }
                }
                self.show();
            }
        }
    }

    /// Each place is watched once. Without room for one more, nothing happens.
    fn change_watch(&mut self, watch: Watch, is_on: bool) {
        let mut slots = self.watches.iter_mut();
        let old = slots.find(|slot| slot.is_some_and(|old| old.address == watch.address));
        let slot = match old {
            Some(slot) => Some(slot),
            None => self.watches.iter_mut().find(|slot| slot.is_none()),
        };
        let is_possible =
            matches!(watch.size, 1 | 2 | 4 | 8) && watch.address.is_multiple_of(watch.size.into());
        let Some(slot) = slot.filter(|_| is_possible) else {
            return;
        };
        *slot = is_on.then_some(watch);
        self.has_watched = true;
        self.tell_watches();
        self.told = Some(Instant::now());
    }

    /// Tells all threads what to watch.
    fn tell_watches(&mut self) {
        // The registers of a running thread cannot be changed.
        self.target.hold_others(None, true);
        for &thread in self.target.threads.keys() {
            self.target.set_watches(thread, &self.watches);
        }
        // Now nobody can write there before the place is watched.
        self.look_at_watches();
        self.target.hold_others(None, false);
    }

    /// Remembers the values of the watched places.
    fn look_at_watches(&mut self) {
        for (watch, seen) in self.watches.iter().zip(&mut self.seen) {
            if let Some(watch) = watch {
                let now = self.target.number(watch.address, watch.size.into());
                *seen = now.unwrap_or(0);
            }
        }
    }

    /// The watched place that the last instruction of a thread has used.
    fn used_watch(&mut self, thread: u32) -> Option<Why> {
        let used = self.target.used_watches(thread);
        let mut all = self.watches.iter().enumerate();
        let (slot, watch) = all.find(|(slot, watch)| used >> slot & 1 == 1 && watch.is_some())?;
        let (slot, address) = (slot, watch.as_ref()?.address);
        let old = self.seen[slot];
        self.look_at_watches();
        Some(Why::Watched {
            address,
            old,
            new: self.seen[slot],
        })
    }

    /// Stops all threads where they are. One of them may have reached a place to stop already:
    /// then it is that one that counts.
    fn stop_threads(&mut self) {
        self.stop_threads_for(Why::Asked);
    }

    fn stop_threads_for(&mut self, why: Why) {
        if self.held.is_some() || !self.is_ready {
            return;
        }
        // First they must stand still: the registers of a running thread cannot be changed.
        self.target.hold_others(None, true);
        self.give_up_step();
        while self.ended.is_none()
            && let Some(event) = next_event(LAST_EVENTS)
        {
            let known = self.target.threads.len();
            self.handle(&event);
            if self.target.threads.len() > known {
                self.target.hold(event.dwThreadId, true);
            }
            if self.held.is_some() {
                self.target.hold_others(None, false);
                return;
            }
        }
        if self.ended.is_some() {
            return;
        }
        self.give_up_step();
        self.held = Some(Held::Threads);
        if !self.target.threads.contains_key(&self.thread) {
            self.thread = self.target.threads.keys().next().copied().unwrap_or(0);
        }
        self.goals.clear();
        self.show_pause(why);
    }

    /// Takes everything back that the debugger has changed, and lets the program go on alone.
    fn leave(&mut self) {
        if !self.is_joined {
            self.stop();
            return;
        }
        self.is_leaving = true;
        self.goals.clear();
        self.keeps.clear();
        self.breakpoints.clear();
        self.watches = [None; MOST_WATCHED];
        // Twice, for threads that were just beginning.
        for _ in 0..2 {
            self.target.hold_others(None, true);
            self.give_up_step();
            let places: Vec<u64> = self.target.patches.keys().copied().collect();
            for place in places {
                self.target.unpatch(place);
            }
            self.tell_watches();
            self.target.hold_others(None, false);
            match self.held.take() {
                Some(Held::Event { id, is_handled }) => go_on(id, is_handled),
                Some(Held::Threads) => self.target.hold_others(None, false),
                None => {}
            }
            // A thread can be about to report something that the debugger has caused. Alone, the
            // program would end at it. So it runs for a moment while the debugger still listens.
            let end = Instant::now() + YOUNG;
            while self.ended.is_none() && Instant::now() < end {
                if let Some(event) = next_event(WAIT) {
                    self.handle(&event);
                }
            }
        }
        if self.ended.is_none() {
            process::leave(self.started.id);
            self.is_left = true;
            self.publish(Some(State::Left));
        }
    }

    /// Ends the program. Windows reports it like any other end.
    fn stop(&mut self) {
        self.is_stopping = true;
        end(self.started.process.0);
        match self.held.take() {
            Some(Held::Event { id, .. }) => go_on(id, true),
            Some(Held::Threads) => self.target.hold_others(None, false),
            None => {}
        }
    }

    fn go(&mut self, how: Move) {
        let Some(held) = self.held.take() else {
            return;
        };
        let thread = self.thread;
        let registers = self.target.registers(thread).unwrap_or_default();
        let bits = if self.target.is_64_bit { 64 } else { 32 };
        let stack = registers.general[4];
        self.goals.clear();
        let mut is_step = false;
        match how {
            Move::Run => {}
            Move::Step => is_step = true,
            Move::Over => match instruction_at(&self.target, registers.next, bits) {
                // `rep` is one instruction, but a step ends after each round of it.
                Some(next)
                    if matches!(
                        next.flow_control(),
                        FlowControl::Call | FlowControl::IndirectCall
                    ) || next.has_rep_prefix()
                        || next.has_repne_prefix() =>
                {
                    self.goals.push(Goal {
                        address: next.next_ip(),
                        only: Some((thread, stack)),
                        why: Why::Step,
                    });
                }
                _ => is_step = true,
            },
            Move::Out => {
                let frames = find_frames(&self.target, &registers, self.target.is_64_bit);
                match frames.get(1) {
                    Some(caller) => self.goals.push(Goal {
                        address: caller.next,
                        only: Some((thread, caller.stack)),
                        why: Why::Step,
                    }),
                    None => is_step = true,
                }
            }
            Move::To(address) => self.goals.push(Goal {
                address,
                only: None,
                why: Why::Step,
            }),
        }
        self.look_at_watches();
        let goals: Vec<u64> = self.goals.iter().map(|goal| goal.address).collect();
        for goal in goals {
            self.target.patch(goal);
        }
        // An error changes where the program goes on, so it does not start from a breakpoint.
        let is_error = matches!(
            held,
            Held::Event {
                is_handled: false,
                ..
            }
        );
        let is_patched = !is_error && self.target.patches.contains_key(&registers.next);
        if is_step || is_patched {
            self.step(thread, is_patched.then_some(registers.next), !is_step);
        }
        self.show_running();
        match held {
            Held::Event { id, is_handled } => go_on(id, is_handled),
            Held::Threads => self.target.hold_others(None, false),
        }
    }

    /// Prepares one single instruction of a thread.
    fn step(&mut self, thread: u32, from: Option<u64>, goes_on: bool) {
        let Some(mut registers) = self.target.registers(thread) else {
            return;
        };
        registers.flags |= ONE_STEP;
        self.target.set_registers(thread, &registers);
        if let Some(from) = from {
            self.target.unpatch(from);
            self.target.hold_others(Some(thread), true);
        }
        self.stepping = Some(Stepping {
            thread,
            start: registers.next,
            from,
            goes_on,
        });
    }

    /// The instruction is done, or something else came first. The other threads go on, and the
    /// breakpoint is back.
    fn end_step(&mut self) -> Option<Stepping> {
        let stepping = self.stepping.take()?;
        if let Some(from) = stepping.from {
            if self.breakpoints.contains_key(&from) || self.goals.iter().any(|g| g.address == from)
            {
                self.target.patch(from);
            }
            self.target.hold_others(Some(stepping.thread), false);
        }
        Some(stepping)
    }

    /// The processor takes the wish for one step back when it is done.
    fn has_stepped(&self) -> bool {
        let Some(stepping) = &self.stepping else {
            return false;
        };
        let now = self.target.registers(stepping.thread).unwrap_or_default();
        now.flags & ONE_STEP == 0 || now.next != stepping.start
    }

    /// Something else came before the step was done. Returns the thread.
    fn cancel_step(&mut self) -> Option<u32> {
        let thread = self.end_step()?.thread;
        if let Some(mut registers) = self.target.registers(thread) {
            registers.flags &= !ONE_STEP;
            self.target.set_registers(thread, &registers);
        }
        Some(thread)
    }

    /// Another thread is more important. The step may be done already, and its report comes later.
    fn give_up_step(&mut self) {
        let thread = self.cancel_step();
        self.given_up.extend(thread);
    }

    fn handle(&mut self, event: &DEBUG_EVENT) {
        let id = (event.dwProcessId, event.dwThreadId);
        // SAFETY: the kind of the event says which part of the union is filled.
        unsafe {
            match event.dwDebugEventCode {
                CREATE_PROCESS_DEBUG_EVENT => {
                    let about = event.u.CreateProcessInfo;
                    self.base = about.lpBaseOfImage as u64;
                    self.thread = id.1;
                    self.target.threads.insert(id.1, about.hThread);
                    self.target.add_module(self.base, path_of(about.hFile));
                    close(about.hFile);
                    self.block = about.lpThreadLocalBase as u64;
                    self.show();
                }
                CREATE_THREAD_DEBUG_EVENT => {
                    let about = event.u.CreateThread;
                    self.target.threads.insert(id.1, about.hThread);
                    if self.watches.iter().any(Option::is_some) {
                        self.target.set_watches(id.1, &self.watches);
                    }
                    self.note(Event::Thread { id: id.1 });
                }
                EXIT_THREAD_DEBUG_EVENT => {
                    if self.stepping.as_ref().is_some_and(|s| s.thread == id.1) {
                        self.end_step();
                    }
                    self.target.threads.remove(&id.1);
                    self.given_up.remove(&id.1);
                    self.note(Event::ThreadEnd { id: id.1 });
                }
                LOAD_DLL_DEBUG_EVENT => {
                    let about = event.u.LoadDll;
                    let base = about.lpBaseOfDll as u64;
                    self.target.add_module(base, path_of(about.hFile));
                    close(about.hFile);
                    // A library can go and come again. Its breakpoints come with it.
                    let end = base + self.target.modules.last().map_or(0, |m| m.size.into());
                    for (&address, _) in self.breakpoints.range(base..end) {
                        self.target.patch(address);
                    }
                    self.note(Event::Library { base });
                }
                UNLOAD_DLL_DEBUG_EVENT => {
                    let base = event.u.UnloadDll.lpBaseOfDll as u64;
                    self.target.remove_module(base);
                    self.show();
                }
                EXIT_PROCESS_DEBUG_EVENT => {
                    self.ended = Some(event.u.ExitProcess.dwExitCode);
                    self.target.threads.clear();
                    self.target.patches.clear();
                    self.show();
                }
                OUTPUT_DEBUG_STRING_EVENT => {
                    let about = event.u.DebugString;
                    let length = usize::from(about.nDebugStringLength).min(LONGEST_TEXT);
                    let text = self
                        .target
                        .read_most(about.lpDebugStringData as u64, length);
                    let text = String::from_utf8_lossy(&text);
                    let text = text.trim_end_matches(['\0', '\r', '\n']).to_string();
                    self.note(Event::Text(text));
                }
                EXCEPTION_DEBUG_EVENT => {
                    let about = event.u.Exception;
                    self.handle_error(id, &about.ExceptionRecord, about.dwFirstChance != 0);
                    return;
                }
                _ => {}
            }
        }
        go_on(id, true);
    }

    fn handle_error(&mut self, id: (u32, u32), about: &EXCEPTION_RECORD, is_first: bool) {
        if self.is_stopping {
            go_on(id, true);
            return;
        }
        let thread = id.1;
        let code = about.ExceptionCode as u32;
        let address = about.ExceptionAddress as u64;
        let is_stepping = self.stepping.as_ref().is_some_and(|s| s.thread == thread);
        let is_step = matches!(code, STEP_64 | STEP_32);
        // The processor reports both in the same way: a step, and that a watched place was used.
        if is_step
            && self.has_watched
            && let Some(why) = self.used_watch(thread)
        {
            self.given_up.remove(&thread);
            if is_stepping {
                self.cancel_step();
            }
            self.pause(id, true, why);
            return;
        }
        match code {
            STEP_64 | STEP_32 if is_stepping => {
                let was_given_up = self.given_up.remove(&thread);
                // The report of an older step can come late. The new one has not begun then.
                if was_given_up && !self.has_stepped() {
                    go_on(id, true);
                    return;
                }
                let goes_on = self.end_step().is_some_and(|step| step.goes_on);
                match goes_on {
                    true => go_on(id, true),
                    false => self.pause(id, true, Why::Step),
                }
            }
            STEP_64 | STEP_32 if self.given_up.remove(&thread) || self.is_leaving => {
                go_on(id, true)
            }
            STEP_64 | STEP_32 if self.has_watched && self.target.used_watches(thread) != 0 => {
                go_on(id, true)
            }
            BREAK_64 | BREAK_32 if !self.target.patches.contains_key(&address) => {
                if is_stepping {
                    self.cancel_step();
                }
                // Windows itself stops each program once when it is loaded, and the 32-bit half of
                // Windows once more.
                if !self.is_ready && self.is_joined {
                    // A thread of Windows has called the debugger. Everything stops, so that the
                    // threads of the program can be seen.
                    self.is_ready = true;
                    if self.is_hidden {
                        self.target.hide(self.block);
                    }
                    go_on(id, true);
                    self.stop_threads_for(Why::Joined);
                } else if !self.is_ready {
                    self.prepare();
                    go_on(id, true);
                } else if code == BREAK_32 && self.stops_again {
                    self.stops_again = false;
                    if self.is_hidden {
                        self.target.hide(self.block);
                    }
                    go_on(id, true);
                } else if self.is_old_breakpoint(address) {
                    self.go_back_to(thread, address);
                    go_on(id, true);
                } else {
                    self.pause(id, true, Why::OwnBreakpoint);
                }
            }
            BREAK_64 | BREAK_32 => {
                if is_stepping {
                    self.cancel_step();
                }
                let stack = self.go_back_to(thread, address);
                let reached = self.goals.iter().find(|goal| {
                    let is_right = |(only, least)| only == thread && stack >= least;
                    goal.address == address && goal.only.is_none_or(is_right)
                });
                let why = reached.map(|goal| goal.why);
                if let Some(why) = why {
                    self.pause(id, true, why);
                } else if self.stops_at(thread, address) {
                    self.pause(id, true, Why::Breakpoint);
                } else {
                    // If another thread does its step now, this one comes here again after it.
                    if self.stepping.is_none() {
                        self.step(thread, Some(address), true);
                    }
                    go_on(id, true);
                }
            }
            _ => {
                if is_stepping {
                    self.cancel_step();
                }
                if is_first
                    && (code & OWN_ERROR != 0 || code == THREAD_NAME || TEXTS.contains(&code))
                {
                    if !TEXTS.contains(&code) && code != THREAD_NAME {
                        self.note(Event::Passed { code, address });
                    }
                    go_on(id, false);
                    return;
                }
                let access = (code == EXCEPTION_ACCESS_VIOLATION as u32
                    && about.NumberParameters >= 2)
                    .then(|| {
                        let access = match about.ExceptionInformation[0] {
                            0 => Access::Read,
                            1 => Access::Write,
                            _ => Access::Run,
                        };
                        (access, about.ExceptionInformation[1] as u64)
                    });
                let is_last = !is_first;
                let why = Why::Error {
                    code,
                    access,
                    is_last,
                };
                self.pause(id, false, why);
            }
        }
    }

    /// Whether there is a breakpoint of the user, and its condition is true.
    fn stops_at(&mut self, thread: u32, address: u64) -> bool {
        let Some(breakpoint) = self.breakpoints.get_mut(&address) else {
            return false;
        };
        let hits = breakpoint.hits + 1;
        let is_true = breakpoint.condition.as_ref().is_none_or(|condition| {
            let registers = self.target.registers(thread).unwrap_or_default();
            condition.holds(&registers, &self.target, hits)
        });
        // Otherwise this thread comes here again at once, and that is the same time.
        if is_true || self.stepping.is_none() {
            breakpoint.hits = hits;
        }
        is_true
    }

    /// A thread can reach a breakpoint while another one is shown. When Windows reports it, the
    /// breakpoint may be gone. The program's own ones are still there.
    fn is_old_breakpoint(&self, address: u64) -> bool {
        let here = self.target.number(address, 1);
        let before = self.target.number(address.wrapping_sub(1), 1);
        here != Some(BREAK.into()) && (before, here) != (Some(0xCD), Some(3))
    }

    /// After a breakpoint the processor is behind the instruction that was written there. Gives the
    /// place of the stack.
    fn go_back_to(&mut self, thread: u32, address: u64) -> u64 {
        let Some(mut registers) = self.target.registers(thread) else {
            return 0;
        };
        registers.next = address;
        self.target.set_registers(thread, &registers);
        registers.general[4]
    }

    /// Everything is loaded, but nothing of the program has run.
    fn prepare(&mut self) {
        self.is_ready = true;
        self.stops_again = !self.target.is_64_bit;
        // Earlier, Windows would not stop here. And its 32-bit half still wants to stop.
        if self.is_hidden && self.target.is_64_bit {
            self.target.hide(self.block);
        }
        let early = self.target.early_functions(self.base);
        self.goals.extend(early.into_iter().map(|address| Goal {
            address,
            only: None,
            why: Why::Early,
        }));
        let header = self.target.number(self.base + 0x3C, 4);
        let start = header.and_then(|at| self.target.number(self.base + at + 40, 4));
        if let Some(start) = start.filter(|&start| start != 0) {
            self.goals.push(Goal {
                address: self.base + start,
                only: None,
                why: Why::Start,
            });
        }
        let goals: Vec<u64> = self.goals.iter().map(|goal| goal.address).collect();
        for address in goals.into_iter().chain(self.breakpoints.keys().copied()) {
            self.target.patch(address);
        }
    }

    fn pause(&mut self, id: (u32, u32), is_handled: bool, why: Why) {
        if self.is_leaving {
            go_on(id, is_handled);
            return;
        }
        self.give_up_step();
        self.held = Some(Held::Event { id, is_handled });
        self.thread = id.1;
        self.show_pause(why);
    }

    fn show_pause(&mut self, why: Why) {
        self.shown = self.thread;
        // Places where it stops once are not needed any more, except the start behind early code.
        if why == Why::Early {
            let now = self.target.registers(self.thread).unwrap_or_default().next;
            self.goals.retain(|goal| goal.address != now);
        } else {
            self.goals.clear();
        }
        let wanted = |place: &u64| {
            self.breakpoints.contains_key(place) || self.goals.iter().any(|g| g.address == *place)
        };
        let unwanted: Vec<u64> = self
            .target
            .patches
            .keys()
            .copied()
            .filter(|p| !wanted(p))
            .collect();
        for place in unwanted {
            self.target.unpatch(place);
        }
        self.publish(Some(State::Paused(why)));
    }

    fn show_running(&mut self) {
        self.publish(Some(State::Running));
    }

    fn note(&mut self, event: Event) {
        if self.events.len() == MOST_EVENTS {
            self.events.remove(0);
        }
        self.events.push(event);
        self.show();
    }

    /// Tells what has changed. The state stays: the other side may just have asked to go on, and
    /// then the program is already called running.
    fn show(&mut self) {
        self.publish(self.ended.map(|code| State::Ended { code }));
    }

    fn publish(&mut self, state: Option<State>) {
        let (mut registers, mut frames) = (Registers::default(), Vec::new());
        if self.held.is_some() {
            registers = self.target.registers(self.shown).unwrap_or_default();
            registers.flags &= !ONE_STEP;
            frames = find_frames(&self.target, &registers, self.target.is_64_bit);
        }
        let mut now = self.shared.lock();
        if let Some(state) = state {
            now.state = state;
        }
        now.version += 1;
        now.base = self.base;
        now.modules.clone_from(&self.target.modules);
        now.threads = self.target.threads.keys().copied().collect();
        now.thread = self.shown;
        now.registers = registers;
        now.frames = frames;
        now.breakpoints = self.breakpoints.keys().copied().collect();
        now.watched = self.watches.iter().flatten().copied().collect();
        let keeps = self.keeps.iter();
        now.held = keeps
            .map(|(&place, bytes)| (place, bytes.clone()))
            .collect();
        now.events.clone_from(&self.events);
        drop(now);
        self.shared.has_changed.notify_all();
    }
}
