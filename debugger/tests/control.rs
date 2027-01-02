//! Debugs the small invented program in `src/bin/target.rs`.
#![cfg(all(windows, target_arch = "x86_64"))]

use std::time::{Duration, Instant};

use odin_eye_debugger::condition::Condition;
use odin_eye_debugger::search::{Kind, Wanted, whole};
use odin_eye_debugger::{Access, Debugger, Event, Move, Snapshot, Start, State, Watch, Why};

const LONG: Duration = Duration::from_secs(20);

fn start(arguments: &str) -> (Debugger, Snapshot) {
    start_as(arguments, false)
}

fn start_as(arguments: &str, is_hidden: bool) -> (Debugger, Snapshot) {
    let debugger = Debugger::start(Start {
        path: env!("CARGO_BIN_EXE_debugger-target").into(),
        arguments: arguments.to_string(),
        is_hidden,
        has_no_window: true,
        joined: None,
    })
    .unwrap();
    let mut now = debugger.wait(LONG);
    // Rust has early functions of its own.
    while now.state == State::Paused(Why::Early) {
        now = go(&debugger, Move::Run);
    }
    assert_eq!(now.state, State::Paused(Why::Start));
    (debugger, now)
}

fn go(debugger: &Debugger, how: Move) -> Snapshot {
    debugger.go(how);
    let now = debugger.wait(LONG);
    assert_ne!(now.state, State::Running, "nothing happened in time");
    now
}

/// Where `double_it` and `count_down` are, counted from the start of the program.
fn places() -> (u64, u64) {
    let (debugger, _) = start("");
    let now = go(&debugger, Move::Run);
    assert_eq!(now.state, State::Ended { code: 3 });
    let text = now.events.iter().find_map(|event| match event {
        Event::Text(text) => Some(text.clone()),
        _ => None,
    });
    let text = text.unwrap();
    let mut numbers = text
        .split(' ')
        .map(|number| u64::from_str_radix(number.trim_start_matches("0x"), 16).unwrap() - now.base);
    (numbers.next().unwrap(), numbers.next().unwrap())
}

#[test]
fn stops_at_the_start_and_sees_the_program() {
    let (debugger, now) = start("");
    assert!(now.is_64_bit);
    assert_eq!(now.modules[0].base, now.base);
    assert!(now.modules[0].path.ends_with("debugger-target.exe"));
    assert!(now.modules.len() > 2);
    assert!(now.threads.contains(&now.thread));
    assert_eq!(debugger.read(now.base, 2), b"MZ");
    assert!(debugger.read(8, 4).is_empty());
    assert_ne!(debugger.read(now.registers.next, 1), [0xCC]);
}

#[test]
fn stops_at_a_breakpoint_and_goes_on_from_there() {
    let (double, _) = places();
    let (debugger, now) = start("double");
    let double = now.base + double;
    debugger.set_breakpoint(double, true);
    let now = go(&debugger, Move::Run);
    assert_eq!(now.state, State::Paused(Why::Breakpoint));
    assert_eq!(now.registers.next, double);
    assert_eq!(now.registers.general[1], 21);
    assert_eq!(now.breakpoints, [double]);
    // The breakpoint itself is not seen.
    assert_ne!(debugger.read(double, 1), [0xCC]);
    assert!(now.frames.len() > 3);

    // Another argument gives another result: it was 42 before.
    debugger.set_register(1, 30);
    let now = go(&debugger, Move::Out);
    assert_eq!(now.state, State::Paused(Why::Step));
    assert_eq!(now.registers.general[0] as u32, 60);
    let now = go(&debugger, Move::Run);
    assert_eq!(now.state, State::Ended { code: 60 });
}

#[test]
fn a_breakpoint_that_is_taken_away_does_not_stop() {
    let (double, _) = places();
    let (debugger, now) = start("double");
    debugger.set_breakpoint(now.base + double, true);
    debugger.set_breakpoint(now.base + double, false);
    assert_eq!(go(&debugger, Move::Run).state, State::Ended { code: 42 });
}

#[test]
fn steps_into_and_over_a_function_that_calls_itself() {
    let (_, count) = places();
    let (debugger, now) = start("count");
    let count = now.base + count;
    debugger.set_breakpoint(count, true);
    let mut now = go(&debugger, Move::Run);
    debugger.set_breakpoint(count, false);
    let (stack, depth) = (now.registers.general[4], now.frames.len());
    // Until the call, and over it: the inner calls come past the same places, but do not count.
    while now.registers.general[0] as u32 != 4 {
        now = go(&debugger, Move::Over);
        assert_eq!(now.state, State::Paused(Why::Step));
        assert!(now.registers.general[4] <= stack);
        assert_eq!(now.frames.len(), depth);
    }

    let (debugger, now) = start("count");
    debugger.set_breakpoint(now.base + (count - now.base), true);
    for more in 0..3 {
        let now = go(&debugger, Move::Run);
        assert_eq!(now.state, State::Paused(Why::Breakpoint));
        assert_eq!(now.registers.general[1], 5 - more);
        assert_eq!(now.frames.len(), depth + more as usize);
    }
    assert!(matches!(
        go(&debugger, Move::Step).state,
        State::Paused(Why::Step)
    ));
}

#[test]
fn stops_at_an_error_and_says_what_happened() {
    let (debugger, _) = start("crash");
    let now = go(&debugger, Move::Run);
    let State::Paused(Why::Error {
        code,
        access,
        is_last,
    }) = now.state
    else {
        panic!("{:?}", now.state);
    };
    assert_eq!((code, is_last), (0xC000_0005, false));
    assert_eq!(access, Some((Access::Read, 0x10)));
    let now = go(&debugger, Move::Run);
    assert!(matches!(
        now.state,
        State::Paused(Why::Error { is_last: true, .. })
    ));
    assert_eq!(
        go(&debugger, Move::Run).state,
        State::Ended { code: 0xC000_0005 }
    );
}

#[test]
fn errors_of_the_language_do_not_stop() {
    let (debugger, _) = start("panic");
    let now = go(&debugger, Move::Run);
    assert_eq!(now.state, State::Ended { code: 9 });
    assert!(
        now.events
            .iter()
            .any(|event| matches!(event, Event::Passed { .. }))
    );
}

#[test]
fn stops_at_the_breakpoint_of_the_program() {
    let (debugger, _) = start("break");
    assert_eq!(
        go(&debugger, Move::Run).state,
        State::Paused(Why::OwnBreakpoint)
    );
    assert_eq!(go(&debugger, Move::Run).state, State::Ended { code: 4 });
}

#[test]
fn can_hide_from_the_program() {
    let (debugger, _) = start("debugged");
    assert_eq!(go(&debugger, Move::Run).state, State::Ended { code: 1 });
    let (debugger, _) = start_as("debugged", true);
    assert_eq!(go(&debugger, Move::Run).state, State::Ended { code: 0 });
}

#[test]
fn counts_each_visit_of_many_threads() {
    let (double, _) = places();
    let (debugger, now) = start("threads");
    let double = now.base + double;
    debugger.set_breakpoint(double, true);
    let mut visits = 0;
    let now = loop {
        let now = go(&debugger, Move::Run);
        if now.state != State::Paused(Why::Breakpoint) {
            break now;
        }
        assert_eq!(now.registers.next, double);
        visits += 1;
    };
    assert_eq!(visits, 200);
    assert_eq!(now.state, State::Ended { code: 98 });
}

#[test]
fn stops_a_running_program_and_ends_it() {
    let (debugger, _) = start("wait");
    for _ in 0..20 {
        debugger.go(Move::Run);
        assert_eq!(
            debugger.wait(Duration::from_millis(20)).state,
            State::Running
        );
        debugger.pause();
        let now = debugger.wait(LONG);
        assert_eq!(now.state, State::Paused(Why::Asked));
        assert!(!now.frames.is_empty());
        assert!(matches!(
            go(&debugger, Move::Over).state,
            State::Paused(Why::Step)
        ));
    }
    debugger.stop();
    // It still counts as paused until Windows reports the end.
    let end = Instant::now() + LONG;
    while !matches!(debugger.look().state, State::Ended { .. }) {
        assert!(Instant::now() < end, "it has not ended in time");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Nobody is there any more to answer.
    assert!(debugger.read(0x10000, 4).is_empty());
}

#[test]
fn changes_memory() {
    let (double, _) = places();
    let (debugger, now) = start("double");
    let double = now.base + double;
    debugger.set_breakpoint(double, true);
    // mov eax, 77; ret
    let new = [0xB8, 77, 0, 0, 0, 0xC3];
    assert!(debugger.write(double, &new));
    assert_eq!(debugger.read(double, 6), new);
    assert_eq!(
        go(&debugger, Move::Run).state,
        State::Paused(Why::Breakpoint)
    );
    assert_eq!(go(&debugger, Move::Run).state, State::Ended { code: 77 });
    assert!(!debugger.write(0x10, &new));
}

#[test]
fn ends_with_everything_that_the_program_started() {
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    let (debugger, _) = start("child");
    debugger.go(Move::Run);
    let end = Instant::now() + LONG;
    let child: u32 = loop {
        let events = debugger.look().events;
        let id = events.iter().find_map(|event| match event {
            Event::Text(text) => text.strip_prefix("child ")?.parse().ok(),
            _ => None,
        });
        if let Some(id) = id {
            break id;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    };
    // SAFETY: the handle is used while it is open, and the end of the test closes it.
    unsafe {
        let child = OpenProcess(PROCESS_SYNCHRONIZE, 0, child);
        assert!(!child.is_null());
        assert_ne!(WaitForSingleObject(child, 0), 0, "it runs");
        drop(debugger);
        assert_eq!(WaitForSingleObject(child, 20_000), 0, "it has ended");
    }
}

/// Four threads reach the breakpoint all the time, also while the program is being stopped.
#[test]
fn busy_threads_survive_everything() {
    let (double, _) = places();
    let (debugger, now) = start("busy");
    let double = now.base + double;
    for round in 0..120 {
        debugger.set_breakpoint(double, round % 3 != 0);
        debugger.go(Move::Run);
        if round % 2 == 0 {
            debugger.pause();
        } else {
            debugger.wait(Duration::from_millis(3));
            debugger.pause();
        }
        let now = debugger.wait(LONG);
        let is_fine = matches!(
            now.state,
            State::Paused(Why::Breakpoint | Why::Asked | Why::Step)
        );
        assert!(is_fine, "{round}: {:?}", now.state);
        let now = match round % 5 {
            0 => go(&debugger, Move::Step),
            1 => go(&debugger, Move::Over),
            _ => now,
        };
        let is_fine = matches!(
            now.state,
            State::Paused(Why::Breakpoint | Why::Asked | Why::Step)
        );
        assert!(is_fine, "{round}: {:?}", now.state);
    }
    // Nothing is left behind in its code.
    debugger.set_breakpoint(double, false);
    debugger.go(Move::Run);
    let now = debugger.wait(Duration::from_millis(300));
    assert_eq!(now.state, State::Running);
}

/// What the program says about itself, as soon as it has said it.
fn wait_for_number(debugger: &Debugger) -> u64 {
    let end = Instant::now() + LONG;
    // The first text says where the functions are.
    loop {
        let events = debugger.look().events;
        let mut texts = events.iter().filter_map(|event| match event {
            Event::Text(text) => Some(text),
            _ => None,
        });
        if let Some(text) = texts.nth(1) {
            return u64::from_str_radix(text.trim_start_matches("0x"), 16).unwrap();
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn finds_changes_and_holds_a_value_while_the_program_runs() {
    let (debugger, _) = start("count_up");
    debugger.go(Move::Run);
    let place = wait_for_number(&debugger);
    let wanted = Wanted::Is(0x5EED_1000_u32.to_le_bytes().to_vec());
    let found = debugger.search(Kind::Whole(4), wanted);
    assert!((1..20).contains(&found.count), "{found:?}");
    let is_there = |address: u64| debugger.matches(20).iter().any(|m| m.address == address);
    assert!(is_there(place + 4));

    // Nothing is known about the other one, only that it grows.
    let all = debugger.search(Kind::Whole(4), Wanted::Any);
    assert!(all.count > 1000 && !all.is_cut, "{all:?}");
    let wait_until_it_grows = || {
        let (end, old) = (Instant::now() + LONG, debugger.read(place, 4));
        while debugger.read(place, 4) == old {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    for _ in 0..3 {
        wait_until_it_grows();
        debugger.search_again(Wanted::Grown);
    }
    assert!(is_there(place), "{:?}", debugger.matches(20));
    wait_until_it_grows();
    debugger.search_again(Wanted::Same);
    assert!(!is_there(place));

    // It is set back again and again.
    debugger.hold(place, Some(50_u32.to_le_bytes().to_vec()));
    assert!((0..20).all(|_| {
        std::thread::sleep(Duration::from_millis(5));
        whole(&debugger.read(place, 4)) < 0x5EED_0000
    }));
    assert_eq!(debugger.look().held.len(), 1);
    debugger.hold(place, None);
    debugger.settle();
    assert!(debugger.look().held.is_empty());
    assert!(debugger.write(place + 4, &77_u32.to_le_bytes()));
    assert_eq!(debugger.wait(LONG).state, State::Ended { code: 5 });
    // Afterwards nobody answers, and nothing waits for ever.
    assert_eq!(debugger.search(Kind::Whole(4), Wanted::Any).count, 0);
}

fn watch(address: u64, is_read_too: bool) -> Watch {
    Watch {
        address,
        size: 4,
        is_read_too,
    }
}

#[test]
fn stops_when_a_place_in_memory_is_used() {
    let (debugger, _) = start("count_up");
    debugger.go(Move::Run);
    let place = wait_for_number(&debugger);
    debugger.watch(watch(place, false), true);
    for _ in 0..20 {
        let now = debugger.wait(LONG);
        let State::Paused(Why::Watched { address, old, new }) = now.state else {
            panic!("{:?}", now.state);
        };
        assert_eq!((address, new), (place, old + 1));
        assert_eq!(whole(&debugger.read(place, 4)) as u64, new);
        debugger.go(Move::Run);
    }
    // A single step over the next line is a step again.
    debugger.wait(LONG);
    debugger.go(Move::Step);
    assert_eq!(debugger.wait(LONG).state, State::Paused(Why::Step));
    debugger.watch(watch(place, false), false);
    // The other number is only read.
    debugger.watch(watch(place + 4, true), true);
    debugger.go(Move::Run);
    let State::Paused(Why::Watched { address, old, new }) = debugger.wait(LONG).state else {
        panic!("it did not stop");
    };
    assert_eq!((address, old), (place + 4, new));
    // What the user writes is no use by the program.
    assert!(debugger.write(place + 4, &77_u32.to_le_bytes()));
    debugger.watch(watch(place + 4, true), false);
    debugger.settle();
    assert!(debugger.look().watched.is_empty());
    debugger.go(Move::Run);
    // It may have read the old number just now.
    assert_eq!(debugger.wait(LONG).state, State::Ended { code: 5 });
}

#[test]
fn new_threads_watch_too() {
    let (debugger, _) = start("count_apart");
    debugger.go(Move::Run);
    let place = wait_for_number(&debugger);
    debugger.watch(watch(place, false), true);
    for round in 0..10 {
        let now = debugger.wait(LONG);
        let State::Paused(Why::Watched { old, new, .. }) = now.state else {
            panic!("{:?}", now.state);
        };
        // A thread that is just beginning when the place is watched can change it unseen.
        let missed = new - old - 3;
        assert!(
            missed == 0 || (round == 0 && missed == 3),
            "{old} {new} {round}"
        );
        debugger.go(Move::Run);
    }
    debugger.watch(watch(place, false), false);
    // It can stand there once more, from before.
    while let State::Paused(_) = debugger.wait(LONG).state {
        debugger.go(Move::Run);
    }
    assert_eq!(debugger.look().state, State::Ended { code: 6 });
}

#[test]
fn a_condition_decides_whether_a_breakpoint_stops() {
    let (_, count) = places();
    for (text, left) in [
        ("ecx == 2", 2),
        ("hits >= 4", 2),
        ("ecx < 4 and hits != 3", 2),
    ] {
        let (debugger, now) = start("count");
        let count = now.base + count;
        debugger.set_breakpoint(count, true);
        debugger.set_condition(count, Condition::parse(text, true, |place| place));
        let now = go(&debugger, Move::Run);
        assert_eq!(now.state, State::Paused(Why::Breakpoint), "{text}");
        assert_eq!(now.registers.general[1] as u32, left, "{text}");
        debugger.set_condition(count, Condition::parse("ecx > 100", true, |place| place));
        assert_eq!(go(&debugger, Move::Run).state, State::Ended { code: 5 });
    }
}

#[test]
fn a_thread_that_is_just_beginning_is_watched() {
    for _ in 0..5 {
        let (debugger, _) = start("count_young");
        debugger.go(Move::Run);
        let place = wait_for_number(&debugger);
        debugger.watch(watch(place, false), true);
        let now = debugger.wait(LONG);
        assert!(matches!(now.state, State::Paused(Why::Watched { .. })));
    }
}

#[test]
fn only_four_places_can_be_watched() {
    let (debugger, now) = start("count_up");
    let stack = now.registers.general[4] & !7;
    for place in 0..6 {
        debugger.watch(watch(stack + place * 8, false), true);
    }
    debugger.watch(watch(stack + 1, false), true);
    debugger.settle();
    assert_eq!(debugger.look().watched.len(), 4);
}

/// A program that was started without the debugger. It counts in a file.
struct Alone {
    program: std::process::Child,
    file: std::path::PathBuf,
}

impl Alone {
    fn new(name: &str) -> Alone {
        let file = std::env::temp_dir().join(format!("odin-eye-{name}-{}", std::process::id()));
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_debugger-target"));
        let program = command.arg("count_outside").arg(&file).spawn().unwrap();
        Alone { program, file }
    }

    /// Waits until it has written a new number.
    fn counts_on(&mut self) {
        let read = || std::fs::read_to_string(&self.file).unwrap_or_default();
        let (old, end) = (read(), Instant::now() + LONG);
        while read() == old || read().is_empty() {
            assert_eq!(self.program.try_wait().unwrap(), None, "it has ended");
            assert!(Instant::now() < end, "it stands still");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn join(&self) -> Debugger {
        let debugger = Debugger::start(Start {
            joined: Some(self.program.id()),
            ..Start::default()
        })
        .unwrap();
        assert_eq!(debugger.wait(LONG).state, State::Paused(Why::Joined));
        debugger
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
        let _ = std::fs::remove_file(&self.file);
    }
}

#[test]
fn joins_a_running_program_and_leaves_it_as_it_was() {
    let (double, _) = places();
    let mut alone = Alone::new("join");
    alone.counts_on();
    let running = odin_eye_debugger::processes();
    let mine = running
        .iter()
        .find(|process| process.id == alone.program.id());
    assert!(mine.unwrap().path.ends_with("debugger-target.exe"));
    for round in 0..10 {
        let debugger = alone.join();
        let now = debugger.look();
        assert!(now.modules[0].path.ends_with("debugger-target.exe"));
        let here = now.registers.next;
        let code = debugger.read(here, 16);
        assert!(now.frames.len() > 1, "{here:x} {code:x?}");
        let place = now.base + double;
        debugger.set_breakpoint(place, true);
        debugger.watch(watch(now.registers.general[4] & !7, false), true);
        debugger.go(Move::Run);
        let now = debugger.wait(LONG);
        assert!(matches!(now.state, State::Paused(_)), "{:?}", now.state);
        match round % 3 {
            // It may run or stand still when the debugger goes.
            0 => debugger.leave(),
            1 => drop(debugger),
            _ => {
                debugger.go(Move::Run);
                debugger.leave();
                debugger.settle();
                assert_eq!(debugger.look().state, State::Left);
            }
        }
        alone.counts_on();
    }
}

#[test]
fn a_program_that_was_joined_can_be_ended() {
    let mut alone = Alone::new("end");
    alone.counts_on();
    let debugger = alone.join();
    debugger.stop();
    assert!(alone.program.wait().is_ok());
    debugger.settle();
    assert_eq!(debugger.look().state, State::Ended { code: 1 });
    let gone = Debugger::start(Start {
        joined: Some(alone.program.id()),
        ..Start::default()
    });
    assert!(gone.is_err());
}

#[test]
fn says_when_a_program_cannot_be_started() {
    let start = Start {
        path: "no such program.exe".into(),
        ..Start::default()
    };
    assert!(Debugger::start(start).is_err());
}
