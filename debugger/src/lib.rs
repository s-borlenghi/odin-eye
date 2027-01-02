//! Runs a program for real and stops it where the user wants. This is the only part of odin-eye
//! that runs anything, and only when it is asked to.
//!
//! Windows only talks to the thread that started the program. So a thread of its own does all the
//! work (`windows/`), and `Debugger` sends it questions. What it knows is in a `Snapshot`.

pub mod condition;
pub mod frames;
pub mod lines;
pub mod search;
#[cfg(all(windows, target_arch = "x86_64"))]
mod windows;

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use condition::Condition;
use frames::Frame;
use search::{Found, Kind, Match, Wanted};

/// Whether programs can be debugged on this system.
pub const IS_SUPPORTED: bool = cfg!(all(windows, target_arch = "x86_64"));
/// Longer pieces of memory are not read at once.
pub const MOST_READ: usize = 64 * 1024;

/// A program that runs now.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub id: u32,
    pub path: PathBuf,
}

/// The running programs that may be looked at, without this one.
pub fn processes() -> Vec<Process> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    return windows::processes();
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    Vec::new()
}

/// How a program is started.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub path: PathBuf,
    /// What stands behind its name in a command line.
    pub arguments: String,
    /// The program does not learn from the usual place that it is debugged.
    pub is_hidden: bool,
    /// The texts of the program are not shown.
    pub has_no_window: bool,
    /// It runs already, and this is its number. Then it is not started, and it goes on when the
    /// debugger is gone.
    pub joined: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Registers {
    /// In the order of the processor: rax, rcx, rdx, rbx, rsp, rbp, rsi, rdi, r8 to r15.
    pub general: [u64; 16],
    /// The address of the next instruction.
    pub next: u64,
    pub flags: u64,
    /// xmm0 to xmm15.
    pub decimals: [u128; 16],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Move {
    /// One instruction. A call leads into the function.
    Step,
    /// One instruction. A call is done completely.
    Over,
    /// Until this function goes back to where it was called.
    Out,
    Run,
    /// Until an address.
    To(u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Access {
    Read,
    Write,
    Run,
}

/// Why the program stands still.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// At the first instruction of the program.
    Start,
    /// The debugger has joined a program that was running.
    Joined,
    /// At code that the program runs before its first instruction.
    Early,
    Breakpoint,
    /// An instruction has used a place that is watched. It is the one before the next.
    Watched {
        address: u64,
        old: u64,
        new: u64,
    },
    /// The program has an instruction that calls a debugger.
    OwnBreakpoint,
    /// A step is done.
    Step,
    /// The user wanted it.
    Asked,
    /// An error. `is_last`: the program did not handle it and ends now.
    Error {
        code: u32,
        access: Option<(Access, u64)>,
        is_last: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Running,
    Paused(Why),
    Ended {
        code: u32,
    },
    /// The debugger has left the program, which goes on alone.
    Left,
}

/// So many places can be watched: the processor does it, and it has no more.
pub const MOST_WATCHED: usize = 4;

/// A place in memory where the program stops when it writes there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Watch {
    /// A multiple of the size.
    pub address: u64,
    /// 1, 2, 4 or 8 bytes.
    pub size: u8,
    /// It also stops when it reads there.
    pub is_read_too: bool,
}

/// The program itself or a library that it uses.
#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    pub base: u64,
    pub size: u32,
    pub path: PathBuf,
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Library {
        base: u64,
    },
    Thread {
        id: u32,
    },
    ThreadEnd {
        id: u32,
    },
    /// A text that the program wrote for a debugger.
    Text(String),
    /// An error that was given to the program without stopping.
    Passed {
        code: u32,
        address: u64,
    },
}

/// What is known about the program now.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub state: State,
    /// Changes with everything that happens.
    pub version: u64,
    pub process: u32,
    pub is_64_bit: bool,
    /// Where the program itself is in memory.
    pub base: u64,
    pub modules: Vec<Module>,
    pub threads: Vec<u32>,
    /// The thread that is shown.
    pub thread: u32,
    pub registers: Registers,
    /// The functions that are not finished, the newest first.
    pub frames: Vec<Frame>,
    pub breakpoints: Vec<u64>,
    pub watched: Vec<Watch>,
    /// The places that always keep their value, and these values.
    pub held: Vec<(u64, Vec<u8>)>,
    /// The newest last. Only the last ones are kept.
    pub events: Vec<Event>,
}

#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))]
enum Question {
    Go(Move),
    Pause,
    Stop,
    /// Only for a program that was joined.
    Leave,
    Breakpoint {
        address: u64,
        is_on: bool,
    },
    /// A breakpoint that is there only stops if this is true.
    Condition {
        address: u64,
        condition: Option<Condition>,
    },
    Watch {
        watch: Watch,
        is_on: bool,
    },
    Thread(u32),
    Register {
        place: usize,
        value: u64,
    },
    Write {
        address: u64,
        bytes: Vec<u8>,
        answer: Sender<bool>,
    },
    Read {
        address: u64,
        size: usize,
        answer: Sender<Vec<u8>>,
    },
    /// Without a kind it searches in what was found before.
    Search {
        kind: Option<Kind>,
        wanted: Wanted,
        answer: Sender<Found>,
    },
    Matches {
        most: usize,
        answer: Sender<Vec<Match>>,
    },
    /// Without bytes the place is free again.
    Hold {
        address: u64,
        bytes: Option<Vec<u8>>,
    },
}

/// What the two threads share.
struct Shared {
    now: Mutex<Snapshot>,
    has_changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Snapshot> {
        self.now.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

/// A program that is debugged. Dropping it ends the program, but leaves one that was joined.
pub struct Debugger {
    questions: Sender<Question>,
    shared: Arc<Shared>,
}

impl Debugger {
    /// Starts a program. It stands still before its first instruction.
    pub fn start(start: Start) -> Result<Debugger, String> {
        let (questions, received) = channel();
        let (answer, answered) = channel();
        #[cfg(all(windows, target_arch = "x86_64"))]
        std::thread::spawn(move || windows::work(start, received, answer));
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        {
            let _: (Start, std::sync::mpsc::Receiver<Question>) = (start, received);
            let _ = answer.send(Err("Programs can only be debugged on Windows.".to_string()));
        }
        let shared: Result<Arc<Shared>, String> = answered
            .recv()
            .unwrap_or_else(|_| Err("The debugger did not start.".to_string()));
        Ok(Debugger {
            questions,
            shared: shared?,
        })
    }

    /// What is known now.
    pub fn look(&self) -> Snapshot {
        self.shared.lock().clone()
    }

    /// Waits until the program stands still or has ended, but not longer than `most`.
    pub fn wait(&self, most: Duration) -> Snapshot {
        let end = Instant::now() + most;
        let mut now = self.shared.lock();
        while now.state == State::Running {
            let Some(rest) = end.checked_duration_since(Instant::now()) else {
                break;
            };
            let waited = self.shared.has_changed.wait_timeout(now, rest);
            now = waited.unwrap_or_else(|broken| broken.into_inner()).0;
        }
        now.clone()
    }

    /// Lets the program go on. Nothing happens if it does not stand still.
    pub fn go(&self, how: Move) {
        {
            let mut now = self.shared.lock();
            if !matches!(now.state, State::Paused(_)) {
                return;
            }
            // So that `wait` does not see the old state.
            now.state = State::Running;
            now.version += 1;
        }
        self.ask(Question::Go(how));
    }

    pub fn pause(&self) {
        self.ask(Question::Pause);
    }

    /// Ends the program, and the programs that it has started.
    pub fn stop(&self) {
        self.ask(Question::Stop);
    }

    /// Lets a program that was joined go on alone, as it was. Others end.
    pub fn leave(&self) {
        self.ask(Question::Leave);
    }

    pub fn set_breakpoint(&self, address: u64, is_on: bool) {
        self.ask(Question::Breakpoint { address, is_on });
    }

    /// The breakpoint there only stops if this is true. Nothing: it always stops.
    pub fn set_condition(&self, address: u64, condition: Option<Condition>) {
        self.ask(Question::Condition { address, condition });
    }

    /// Stops when an instruction uses a place in memory. What the system itself does there is not
    /// seen. If there is no room for one more, it is not in `Snapshot::watched` afterwards.
    pub fn watch(&self, watch: Watch, is_on: bool) {
        self.ask(Question::Watch { watch, is_on });
    }

    /// Shows another thread. Steps are always those of the thread that stopped.
    pub fn show_thread(&self, id: u32) {
        self.ask(Question::Thread(id));
    }

    /// `place` as in `Registers::general`, or 16 for the next instruction.
    pub fn set_register(&self, place: usize, value: u64) {
        self.ask(Question::Register { place, value });
    }

    /// The bytes at an address, up to the first one that cannot be read. Breakpoints do not show.
    pub fn read(&self, address: u64, size: usize) -> Vec<u8> {
        let (answer, answered) = channel();
        let size = size.min(MOST_READ);
        self.ask(Question::Read {
            address,
            size,
            answer,
        });
        answered.recv().unwrap_or_default()
    }

    /// Waits until everything that was asked before is done.
    pub fn settle(&self) {
        self.read(0, 0);
    }

    /// Changes bytes in the memory of the program. The file stays as it is.
    pub fn write(&self, address: u64, bytes: &[u8]) -> bool {
        let (answer, answered) = channel();
        self.ask(Question::Write {
            address,
            bytes: bytes.to_vec(),
            answer,
        });
        answered.recv().unwrap_or_default()
    }

    /// Searches all memory that the program may change. It may run meanwhile.
    pub fn search(&self, kind: Kind, wanted: Wanted) -> Found {
        self.ask_search(Some(kind), wanted)
    }

    /// Keeps only those places of the last search that fit now.
    pub fn search_again(&self, wanted: Wanted) -> Found {
        self.ask_search(None, wanted)
    }

    fn ask_search(&self, kind: Option<Kind>, wanted: Wanted) -> Found {
        let (answer, answered) = channel();
        self.ask(Question::Search {
            kind,
            wanted,
            answer,
        });
        answered.recv().unwrap_or_default()
    }

    /// The first places of the last search.
    pub fn matches(&self, most: usize) -> Vec<Match> {
        let (answer, answered) = channel();
        self.ask(Question::Matches { most, answer });
        answered.recv().unwrap_or_default()
    }

    /// Writes these bytes there again and again while the program runs. Nothing: no more.
    pub fn hold(&self, address: u64, bytes: Option<Vec<u8>>) {
        self.ask(Question::Hold { address, bytes });
    }

    /// Fails only if the program has ended, and then there is nothing to do.
    fn ask(&self, question: Question) {
        let _ = self.questions.send(question);
    }
}

impl Drop for Debugger {
    fn drop(&mut self) {
        self.leave();
        // Until then, nobody else can join the same program.
        self.settle();
    }
}
