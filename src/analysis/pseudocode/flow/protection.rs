//! Compilers protect the end of the stack: a function puts a secret number there and looks at it
//! again before it returns. That says nothing about what the program does, so it is left out.

use crate::analysis::Program;
use crate::analysis::pseudocode::flow::{Flow, registers_in, values_in};
use crate::analysis::pseudocode::lift::{Action, Block, Step, Target};
use crate::analysis::pseudocode::structure::Ways;
use crate::analysis::pseudocode::value::*;

/// Ends the program if the number has changed.
const WINDOWS_CHECK: &str = "__security_check_cookie";
const LINUX_FAILED: &str = "__stack_chk_fail";
/// Where Linux keeps the number, behind `fs`.
const LINUX_PLACE: u64 = 0x28;

/// Removes the looks at the number. Returns whether there were any. `names` says what a place in
/// the file is called.
pub fn remove_checks(program: &Program, blocks: &mut [Block], ways: &mut [Ways]) -> bool {
    let calls = |action: &Action, name: &str| {
        matches!(action, Action::Call { target: Target::Place(place), .. }
            if program.name_of(*place).is_some_and(|found| found == name))
    };
    let mut is_protected = false;
    let mut fails = vec![false; blocks.len()];
    for (block, fails) in blocks.iter_mut().zip(&mut fails) {
        let check = block.steps.iter();
        let mut check = check.enumerate();
        if let Some((place, _)) = check.find(|(_, step)| calls(&step.action, WINDOWS_CHECK)) {
            block.steps.remove(place);
            // The number was mixed with an address before it was put on the stack.
            let mixes = |step: &Step| {
                matches!(
                    &step.action,
                    Action::Set(
                        Variable::Register(RCX),
                        Value::Pair {
                            operation: Operation::Xor,
                            ..
                        }
                    )
                ) || matches!(&step.action, Action::Set(Variable::Flag(_), _))
            };
            let first = block.steps[..place].iter().rposition(|step| !mixes(step));
            block.steps.drain(first.map_or(0, |first| first + 1)..place);
            is_protected = true;
        }
        *fails = block
            .steps
            .iter()
            .any(|step| calls(&step.action, LINUX_FAILED));
    }
    for (block, ways) in blocks.iter_mut().zip(ways) {
        if let [yes, no] = ways[..]
            && fails[yes] != fails[no]
        {
            *ways = vec![if fails[yes] { no } else { yes }];
            block.question = None;
            is_protected = true;
        }
    }
    is_protected
}

impl Flow<'_> {
    /// Removes the steps that put the number on the stack, after the looks at it are gone.
    pub fn remove_secret(&mut self, program: &Program) {
        let cookie = program.load_config.cookie;
        let cookie = cookie.map(|cookie| program.header.image_base.wrapping_add(cookie.into()));
        let is_linux_place = |place: &Value| {
            place.mentions(Variable::Register(FS))
                && place.has(|part| *part == Value::Number(LINUX_PLACE))
        };
        let is_secret = |value: &Value| {
            value.has(|part| match part {
                Value::Read { place, .. } => match **place {
                    Value::Number(number) => Some(number) == cookie,
                    _ => is_linux_place(place),
                },
                _ => false,
            })
        };
        for &block in self.order {
            // The number on its way to the stack can stand in a register.
            let mut holds = 0;
            self.blocks[block].steps.retain(|step| {
                let is_write = matches!(step.action, Action::Write { .. } | Action::Push(_));
                let mut values = values_in(&step.action);
                let has_secret =
                    values.any(|value| is_secret(value) || registers_in(value) & holds != 0);
                if let Action::Set(Variable::Register(place), _) = step.action {
                    holds = holds & !(1 << place) | u128::from(has_secret) << place;
                } else if !is_write {
                    holds &= !super::written_by(&step.action);
                }
                // In 32-bit programs `push` also moves the top of the stack.
                !(has_secret && matches!(step.action, Action::Write { .. }))
            });
        }
        self.remove_unused();
    }
}
