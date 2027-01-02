//! Finds out which bytes of each register are still needed.
//!
//! An instruction such as `mov r8b, [rcx]` only writes the lowest byte of `r8`. The other bytes
//! stay, so it looks as if the old value was used. If nobody looks at them later, the register
//! simply gets a new value. Without this, a function would seem to get arguments that it has not.

use super::Flow;
use crate::analysis::pseudocode::lift::Action;
use crate::analysis::pseudocode::value::*;

/// One bit for each byte of each register.
type Bytes = [u8; XMM0 as usize];

const WHOLE: u8 = 0xFF;

fn lowest(size: u8) -> u8 {
    WHOLE >> (8 - size.clamp(1, 8))
}

/// All bytes up to the highest one of these.
fn up_to(bytes: u8) -> u8 {
    match bytes {
        0 => 0,
        bytes => WHOLE >> bytes.leading_zeros(),
    }
}

/// Adds the bytes of registers that `bytes` of a value depend on.
fn need(value: &Value, bytes: u8, needed: &mut Bytes) {
    if bytes == 0 {
        return;
    }
    match value {
        Value::Variable(Variable::Register(place)) => {
            if let Some(known) = needed.get_mut(usize::from(*place)) {
                *known |= bytes;
            }
        }
        Value::Cut { size, value } => need(value, bytes & lowest(*size), needed),
        Value::Signed { from, value, .. } => need(value, lowest(*from), needed),
        Value::Insert {
            shift,
            size,
            whole,
            value,
        } => {
            let hole = lowest(*size) << (shift / 8);
            need(whole, bytes & !hole, needed);
            if bytes & hole != 0 {
                need(value, lowest(*size), needed);
            }
        }
        Value::Pair {
            operation, a, b, ..
        } if operation.works_on_parts() => {
            // A lower byte never depends on a higher one.
            need(a, up_to(bytes), needed);
            need(b, up_to(bytes), needed);
        }
        value => value.each(&mut |part| {
            if let Value::Variable(Variable::Register(place)) = part
                && let Some(known) = needed.get_mut(usize::from(*place))
            {
                *known = WHOLE;
            }
        }),
    }
}

impl Flow<'_> {
    /// Takes the old value out of registers that are only partly written, if nobody needs the rest.
    /// Like `find_used`, this goes round until nothing changes.
    pub fn forget_old_parts(&mut self) {
        let mut at_start = vec![Bytes::default(); self.blocks.len()];
        let at_end = |block: usize, at_start: &[Bytes]| {
            let mut needed = Bytes::default();
            for &next in &self.ways[block] {
                let bytes = needed.iter_mut().zip(at_start[next]);
                bytes.for_each(|(all, more)| *all |= more);
            }
            needed
        };
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &block in self.order.iter().rev() {
                let mut needed = at_end(block, &at_start);
                if let Some(question) = &self.blocks[block].question {
                    need(question, WHOLE, &mut needed);
                }
                for step in self.blocks[block].steps.iter().rev() {
                    self.needed_before(&step.action, &mut needed);
                }
                has_changed |= needed != at_start[block];
                at_start[block] = needed;
            }
        }

        let ends: Vec<Bytes> = (0..self.blocks.len())
            .map(|block| at_end(block, &at_start))
            .collect();
        for &block in self.order {
            let mut needed = ends[block];
            if let Some(question) = &self.blocks[block].question {
                need(question, WHOLE, &mut needed);
            }
            let mut steps = std::mem::take(&mut self.blocks[block].steps);
            for step in steps.iter_mut().rev() {
                if let Action::Set(Variable::Register(place @ 0..XMM0), value) = &mut step.action
                    && let Value::Insert {
                        shift: 0,
                        size,
                        value: part,
                        ..
                    } = value
                    && needed[usize::from(*place)] & !lowest(*size) == 0
                {
                    *value = cut(*size, std::mem::replace(part, Value::Number(0)));
                }
                self.needed_before(&step.action, &mut needed);
            }
            self.blocks[block].steps = steps;
        }
    }

    /// From what is needed after an action to what is needed before it.
    fn needed_before(&self, action: &Action, needed: &mut Bytes) {
        match action {
            Action::Set(Variable::Register(place @ 0..XMM0), value) => {
                let bytes = std::mem::take(&mut needed[usize::from(*place)]);
                need(value, bytes, needed);
            }
            Action::Write { size, place, value } => {
                need(place, WHOLE, needed);
                need(value, lowest(*size), needed);
            }
            action => {
                let read = self.used_by(action, 0, true);
                let kept = self.used_by(action, Places::MAX, true);
                for (place, bytes) in needed.iter_mut().enumerate() {
                    if read >> place & 1 == 1 {
                        *bytes = WHOLE;
                    } else if kept >> place & 1 == 0 {
                        *bytes = 0;
                    }
                }
            }
        }
    }
}
