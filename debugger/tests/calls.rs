//! Checks the list of calls at each of many steps of a real program.
#![cfg(all(windows, target_arch = "x86_64"))]

use std::time::Duration;

use odin_eye_debugger::{Debugger, Move, Start, State, Why};

const LONG: Duration = Duration::from_secs(20);

/// The start of a program has all kinds of code: calls, jumps between functions, ends of them.
#[test]
fn the_list_of_calls_reaches_the_start_at_every_step() {
    let debugger = Debugger::start(Start {
        path: env!("CARGO_BIN_EXE_debugger-target").into(),
        arguments: "double".to_string(),
        has_no_window: true,
        ..Start::default()
    })
    .unwrap();
    let mut now = debugger.wait(LONG);
    while now.state == State::Paused(Why::Early) {
        debugger.go(Move::Run);
        now = debugger.wait(LONG);
    }
    let first = now.frames.last().unwrap().next;
    for step in 0..3000 {
        debugger.go(Move::Step);
        now = debugger.wait(LONG);
        assert_eq!(now.state, State::Paused(Why::Step));
        let last = now.frames.last().unwrap().next;
        assert_eq!(last, first, "step {step} at {:x}", now.registers.next);
    }
}
