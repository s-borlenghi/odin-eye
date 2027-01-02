//! What 32-bit programs push on the stack: arguments for calls, registers that are only saved, and
//! values that are fetched again with `pop`.

use crate::analysis::pseudocode::flow::{
    Flow, SAVED, is_looked_at, registers_in, values_in, written_by,
};
use crate::analysis::pseudocode::lift::floats::FLOAT_RESULT;
use crate::analysis::pseudocode::lift::{Action, Step};
use crate::analysis::pseudocode::value::*;

/// A value that was pushed in the current block and is still on the stack.
#[derive(Debug, Clone)]
pub struct Pushed {
    /// The steps that put it there.
    pub steps: Vec<usize>,
    /// Where it is, counted from the top of the stack at the start of the block.
    pub depth: i64,
    /// Nothing if it is not certain any more.
    pub value: Option<Value>,
    /// Something else uses it too, so it must stay on the stack.
    pub is_used: bool,
    is_saved: bool,
    /// A function got it already and may have changed it.
    is_given: bool,
}

#[derive(Debug, Default)]
pub struct Pushes {
    /// The last one is on top.
    list: Vec<Pushed>,
    /// Where the top of the stack is now.
    pub depth: i64,
}

impl Pushes {
    pub fn add(&mut self, step: usize, value: Option<Value>, is_saved: bool) {
        self.depth -= 4;
        // A place counted from the top of the stack is another one after this step.
        let is_lasting = |value: &Value| registers_in(value) >> RSP & 1 == 0;
        self.list.push(Pushed {
            steps: vec![step],
            depth: self.depth,
            value: value.filter(is_lasting),
            is_used: false,
            is_given: false,
            is_saved,
        });
    }

    /// The top of the stack moves, or goes to a place that is not known.
    pub fn shift(&mut self, by: Option<i64>) {
        match by {
            Some(by) => {
                self.depth += by;
                self.list.retain(|pushed| pushed.depth >= self.depth);
            }
            None => self.list.clear(),
        }
    }

    pub fn forget(&mut self, is_wrong: impl Fn(&Value) -> bool) {
        for pushed in &mut self.list {
            pushed.value.take_if(|value| is_wrong(value));
        }
    }

    /// Something uses a place above the top. `is_read`: it only reads it.
    pub fn look(&mut self, distance: i64, size: i64, is_read: bool) {
        let place = self.depth + distance;
        for pushed in &mut self.list {
            if pushed.depth < place + size && place < pushed.depth + 4 {
                pushed.is_used = true;
                pushed.value.take_if(|_| !is_read);
            }
        }
    }

    /// A step writes to a place above the top. Numbers with a fraction are pushed like this.
    /// Without a value, only the place itself tells what stands there.
    pub fn write(&mut self, step: usize, distance: i64, size: u8, value: Option<&Value>) {
        let place = self.depth + distance;
        let pushed = self.list.iter_mut().find(|pushed| pushed.depth == place);
        match (pushed, size) {
            (Some(pushed), 4) => {
                let is_lasting = |value: &&Value| registers_in(value) >> RSP & 1 == 0;
                pushed.value = value.filter(is_lasting).cloned();
                pushed.steps.push(step);
                pushed.is_saved = false;
            }
            _ => self.look(distance, size.into(), false),
        }
    }

    /// The values on top, without gaps, at most so many. The top one comes first. `is_place_known`:
    /// a value that is not certain any more can still be read from its place.
    pub fn take(&mut self, count: usize, is_place_known: bool) -> Vec<Pushed> {
        let mut taken: Vec<Pushed> = Vec::new();
        while taken.len() < count {
            let place = self.depth + taken.len() as i64 * 4;
            let next = self.list.pop_if(|pushed| {
                let is_usable = is_place_known && !pushed.is_given || pushed.value.is_some();
                pushed.depth == place && !pushed.is_saved && is_usable
            });
            match next {
                Some(next) => taken.push(next),
                None => break,
            }
        }
        taken
    }

    /// These were taken, but they stay on the stack.
    pub fn give_back(&mut self, taken: impl DoubleEndedIterator<Item = Pushed>) {
        self.list.extend(taken.rev().map(|pushed| Pushed {
            value: None,
            is_given: true,
            ..pushed
        }));
    }

    /// Whether the value on top is certain.
    pub fn has_value(&self) -> bool {
        let top = self.list.last();
        top.is_some_and(|pushed| pushed.depth == self.depth && pushed.value.is_some())
    }

    pub fn take_saved(&mut self) -> Option<Pushed> {
        let depth = self.depth;
        self.list
            .pop_if(|pushed| pushed.depth == depth && pushed.is_saved && pushed.value.is_some())
    }
}

impl Flow<'_> {
    /// If nobody uses what `pop` puts into one of these registers, only the top of the stack moves.
    pub fn remove_dead_pops(&mut self, registers: Places) {
        let at_end = self.find_used(true);
        for &block in self.order {
            let mut steps = std::mem::take(&mut self.blocks[block].steps);
            let question = self.blocks[block].question.as_ref();
            let mut used = at_end[block] | question.map_or(0, registers_in);
            for step in steps.iter_mut().rev() {
                if let Action::Pop(place) = step.action
                    && registers >> place & 1 == 1
                    && used >> place & 1 == 0
                {
                    step.action = move_stack(4);
                }
                used = self.used_by(&step.action, used, true);
            }
            self.blocks[block].steps = steps;
        }
    }

    /// What is still pushed in the end. If something uses it, it becomes a variable; if it only
    /// keeps a register for the function that called this one, it means nothing to the reader.
    pub fn settle_pushes(&mut self, before: &[Vec<usize>]) {
        self.remove_dead_pops(Places::MAX);
        // First the values that are fetched again. Afterwards it is clear which places are used.
        // Something is used of which it is not known where on the stack it is.
        let mut is_open = false;
        self.change_steps(|_, top, step| match (&step.action, top) {
            (&Action::Pop(place), Some(top)) => {
                let value = read(4, Value::Stack(top));
                let set = Action::Set(Variable::Register(place), value);
                vec![set, move_stack(4)]
            }
            (action, _) => {
                is_open |= matches!(action, Action::Pop(_))
                    || near_top_of(action).is_none()
                        && values_in(action).any(|value| registers_in(value) >> RSP & 1 == 1);
                vec![action.clone()]
            }
        });

        let questions = self
            .order
            .iter()
            .filter_map(|&b| self.blocks[b].question.as_ref());
        is_open |= questions.fold(0, |sum, question| sum | registers_in(question)) >> RSP & 1 == 1;

        let looked_at = self.find_looked_at();
        let first = self.order.first().copied();
        let shown = std::mem::take(&mut self.shown);
        let mut written = self.find_written(before);
        let mut left_out = 0;
        // Short functions push `ecx` only to make room for one variable.
        let mut makes_room = first.is_some_and(|first| before[first].is_empty());
        self.change_steps(|block, top, step| {
            let written = &mut written[block];
            let is_saved = saves(&step.action, *written);
            makes_room &= Some(block) == first && !matches!(step.action, Action::Call { .. });
            let is_room = makes_room
                && *written >> RCX & 1 == 0
                && step.action == Action::Push(cut(4, register(RCX)));
            *written |= written_by(&step.action);

            let Action::Push(value) = &step.action else {
                return vec![step.action.clone()];
            };
            let slot = top.map(|top| top - 4);
            // Calculations with the address of a saved register do not need its value.
            let is_used = |slot: i64| match is_saved {
                true => looked_at.binary_search(&(slot, 4)).is_ok(),
                false => is_looked_at(&looked_at, slot, 4),
            };
            let means_nothing = is_saved || is_room || shown.contains(&step.address);
            match slot {
                // It already stands there. What the caller put there is worth a line.
                Some(slot) if slot < 0 && *value == read(4, Value::Stack(slot)) => {
                    vec![move_stack(-4)]
                }
                Some(slot) if is_used(slot) || !means_nothing => {
                    let write = Action::Write {
                        size: 4,
                        place: Value::Stack(slot),
                        value: value.clone(),
                    };
                    vec![write, move_stack(-4)]
                }
                _ if means_nothing && !is_open => {
                    if is_saved {
                        left_out |= registers_in(value);
                    }
                    vec![move_stack(-4)]
                }
                _ => vec![step.action.clone()],
            }
        });

        self.unsure |= left_out;

        // Where the top is known, nobody needs to see how it moves.
        self.change_steps(|_, top, step| match (near_top_of(&step.action), top) {
            (Some(by), Some(top)) => {
                let place = Variable::Register(RSP);
                vec![Action::Set(place, Value::Stack(top + by))]
            }
            _ => vec![step.action.clone()],
        });
        for &block in self.order {
            let steps = &mut self.blocks[block].steps;
            steps.dedup_by(|next, step| {
                let (Some(a), Some(b)) = (near_top_of(&step.action), near_top_of(&next.action))
                else {
                    return false;
                };
                step.action = move_stack(a + b);
                true
            });
            steps.retain(|step| near_top_of(&step.action) != Some(0));
        }
    }

    /// Replaces each step by others. `change` gets the block, and where the top of the stack is
    /// before the step.
    fn change_steps(&mut self, mut change: impl FnMut(usize, Option<i64>, &Step) -> Vec<Action>) {
        let mut known = self.find_known();
        for &block in self.order {
            let known = &mut known[block];
            let steps = std::mem::take(&mut self.blocks[block].steps);
            let mut new: Vec<Step> = Vec::with_capacity(steps.len());
            for step in steps {
                let top = match known[RSP as usize] {
                    Some(Value::Stack(top)) => Some(top),
                    _ => None,
                };
                let actions = change(block, top, &step).into_iter();
                new.extend(actions.map(|action| Step {
                    address: step.address,
                    action,
                }));
                self.follow_known(known, &step.action);
            }
            self.blocks[block].steps = new;
        }
    }
}

/// Whether an action only saves a register that belongs to the function that called this one.
/// `written`: the registers that were changed before it.
pub fn saves(action: &Action, written: Places) -> bool {
    matches!(action, Action::Push(value)
        if SAVED.iter().any(|&r| *value == cut(4, register(r)) && written >> r & 1 == 0))
}

/// How far a place is above the top of the stack.
pub fn near_top(place: &Value) -> Option<i64> {
    let top = cut(4, register(RSP));
    match place {
        place if *place == top => Some(0),
        Value::Pair {
            operation: Operation::Add,
            a,
            b,
            ..
        } if **a == top => match **b {
            Value::Number(distance) => Some(i64::from(distance as u32 as i32)),
            _ => None,
        },
        _ => None,
    }
}

/// How far an action moves the top of the stack, if it only does that.
pub fn near_top_of(action: &Action) -> Option<i64> {
    match action {
        Action::Set(Variable::Register(RSP), value) => near_top(value),
        _ => None,
    }
}

pub fn move_stack(by: i64) -> Action {
    let top = cut(4, register(RSP));
    let by = Value::Number(by as u64 & mask(4));
    Action::Set(Variable::Register(RSP), pair(Operation::Add, 4, top, by))
}

/// How many arguments the program removes after a call, with `add esp, 8` or `pop ecx`.
pub fn cleaned_after(after: &[Step]) -> Option<usize> {
    // The result of the call can stand between them.
    let is_result =
        |step: &&Step| matches!(&step.action, Action::Say { text, .. } if text == FLOAT_RESULT);
    let after = after.iter().filter(|step| !is_result(step));
    let moves = after.map_while(|step| near_top_of(&step.action));
    let sum: i64 = moves.take_while(|&by| by > 0).sum();
    (sum > 0).then_some((sum / 4) as usize)
}
