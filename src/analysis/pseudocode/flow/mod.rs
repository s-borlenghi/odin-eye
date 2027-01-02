//! Makes the steps of a function shorter without changing what they do.
//!
//! Values are put where they are used, what nobody uses is removed, and addresses on the stack are
//! followed. Calls are taken to keep the rules of the system: which registers they may change, and
//! which ones hold the arguments.

pub mod ends;
pub mod entries;
mod parts;
pub mod protection;

use std::cell::RefCell;
use std::collections::HashSet;

use crate::analysis::pseudocode::calls::pushes::{
    Pushes, cleaned_after, move_stack, near_top, near_top_of, saves,
};
use crate::analysis::pseudocode::calls::rules::Rules;
use crate::analysis::pseudocode::calls::stack::Stack;
use crate::analysis::pseudocode::lift::{Action, Block, Step, Target};
use crate::analysis::pseudocode::structure::Ways;
use crate::analysis::pseudocode::value::*;

/// Registers that a 32-bit function must give back as they were: ebx, ebp, esi, edi. Before they are
/// written, their value is only saved and means nothing.
pub const SAVED: [u8; 4] = [3, RBP, 6, 7];
/// Longer calculations are not put into others.
const LONGEST_VALUE: usize = 24;

pub const fn bits(places: &[u8]) -> Places {
    let mut bits = 0;
    let mut place = 0;
    while place < places.len() {
        bits |= 1 << places[place];
        place += 1;
    }
    bits
}

/// Everything that another function could look at. The older decimal numbers are followed exactly.
const ALL: Places = (1 << FLOAT) - 1;

pub struct Flow<'a> {
    pub blocks: Vec<Block>,
    pub ways: &'a [Ways],
    pub order: &'a [usize],
    pub is_64_bit: bool,
    pub is_arm: bool,
    pub rules: &'static Rules,
    /// Where something is pushed that is shown as an argument, but stays on the stack.
    pub shown: HashSet<u32>,
    /// The result of the function is a decimal number, which is shown at `return`.
    pub gives_decimal: bool,
    /// Saved registers that are left out although something could still read their places.
    pub unsure: Places,
}

/// What is known about registers: only numbers and addresses on the stack.
pub type Known = [Option<Value>; XMM0 as usize];

impl Flow<'_> {
    pub fn simplify(&mut self) {
        let mut before = vec![Vec::new(); self.blocks.len()];
        for &block in self.order {
            for &next in &self.ways[block] {
                before[next].push(block);
            }
        }
        if self.is_64_bit {
            self.guess_arguments(&before);
        } else {
            self.remove_dead_pops(1 << RCX);
            self.find_cleaned(&before);
        }
        self.resolve_stack();
        // What the first round makes simpler is a chance for the second one.
        for _ in 0..2 {
            self.forget_old_parts();
            let known = self.find_known();
            self.move_values(&before, known);
            self.remove_unused();
        }
        if self.is_64_bit {
            self.remove_saved(&before);
        } else {
            self.settle_pushes(&before);
        }
        if !self.calculates_with_stack() {
            self.unsure = 0;
        }
    }

    /// A function that calls nothing, never writes `rax` and fills `xmm0` gives back a decimal
    /// number.
    pub fn find_decimal_result(&mut self) {
        let mut written = 0;
        for &block in self.order {
            for step in &self.blocks[block].steps {
                if matches!(step.action, Action::Call { .. }) {
                    return;
                }
                written |= written_by(&step.action);
            }
        }
        if !self.is_64_bit || written >> RAX & 1 == 1 || written >> XMM0 & 1 == 0 {
            return;
        }
        self.gives_decimal = true;
        for &block in self.order {
            for step in &mut self.blocks[block].steps {
                if let Action::Return(value) = &mut step.action {
                    *value = register(XMM0);
                }
            }
        }
    }

    /// Something is calculated in `xmm0`, so the result can also be there.
    pub fn may_give_decimal(&self) -> bool {
        let fills = |action: &Action| match action {
            Action::Set(Variable::Register(XMM0), value) => {
                !matches!(value, Value::Number(_) | Value::Read { size: 16.., .. })
            }
            Action::Say { result, .. } => *result == Some(XMM0),
            _ => false,
        };
        self.order.iter().any(|&block| {
            let mut steps = self.blocks[block].steps.iter();
            steps.any(|step| fills(&step.action))
        })
    }

    /// If `rax` was never written on the way to one of the ends, the function gives back nothing:
    /// whoever calls it would get what was there before. Not on ARM, where the first argument
    /// stands in the same register and can be the result. O(n) steps.
    pub fn forget_result(&mut self) {
        if self.is_arm || self.gives_decimal || self.may_give_decimal() {
            return;
        }
        let is_result = |value: &Value| registers_in(value) == 1 << RAX;
        let mut open: Vec<usize> = self.order.first().copied().into_iter().collect();
        let mut seen = vec![false; self.blocks.len()];
        let mut is_empty = false;
        while let Some(block) = open.pop() {
            if std::mem::replace(&mut seen[block], true) {
                continue;
            }
            let end = self.blocks[block].steps.iter().find(|step| {
                matches!(step.action, Action::Call { .. } | Action::Return(_))
                    || written_by(&step.action) >> RAX & 1 == 1
            });
            match end.map(|step| &step.action) {
                Some(Action::Return(value)) => is_empty |= is_result(value),
                Some(_) => {}
                None => open.extend(&self.ways[block]),
            }
        }
        if !is_empty {
            return;
        }
        for &block in self.order {
            for step in &mut self.blocks[block].steps {
                if let Action::Return(value) = &mut step.action
                    && is_result(value)
                {
                    *value = Value::Unknown(String::new());
                }
            }
        }
    }

    /// How many arguments on the stack a function of a 32-bit program looks at. Nothing if that is
    /// not certain.
    pub fn count_stack_arguments(mut self) -> Option<u8> {
        let mut before = vec![Vec::new(); self.blocks.len()];
        for &block in self.order {
            for &next in &self.ways[block] {
                before[next].push(block);
            }
        }
        self.find_cleaned(&before);
        self.resolve_stack();
        for &block in self.order {
            let block = &self.blocks[block];
            let steps = block.steps.iter();
            let steps = steps.filter(|step| near_top_of(&step.action).is_none());
            let mut values = steps.flat_map(|step| values_in(&step.action));
            let is_open = |value: &Value| registers_in(value) >> RSP & 1 == 1;
            if values.any(is_open) || block.question.as_ref().is_some_and(is_open) {
                return None;
            }
        }
        // The first one stands behind the address where the function goes back to.
        let last = self.find_looked_at().last().map_or(0, |&(place, _)| place);
        u8::try_from((last / 4).max(0)).ok()
    }

    /// Writes the addresses on the stack that are known. So it can be seen which places are used.
    fn resolve_stack(&mut self) {
        let mut known = self.find_known();
        for &block in self.order {
            let known = &mut known[block];
            let mut steps = std::mem::take(&mut self.blocks[block].steps);
            let resolve = |value: &mut Value, known: &Known| {
                if registers_in(value) & bits(&[RSP, RBP]) != 0 {
                    *value = value.clone().replace(&|variable| match variable {
                        Variable::Register(place @ (RSP | RBP)) => known[place as usize].clone(),
                        _ => None,
                    });
                }
            };
            for step in &mut steps {
                let next = step.action.clone();
                match &mut step.action {
                    // How far this moves is still of interest.
                    Action::Set(Variable::Register(RSP), _) => {}
                    Action::Set(_, value)
                    | Action::Push(value)
                    | Action::Return(value)
                    | Action::Jump(value)
                    | Action::LeaveIf(value, _) => resolve(value, known),
                    Action::Write { place, value, .. } => {
                        resolve(place, known);
                        resolve(value, known);
                    }
                    Action::Call { target, .. } => {
                        if let Target::Value(value) = target {
                            resolve(value, known);
                        }
                    }
                    Action::Do { values, .. } | Action::Say { values, .. } => {
                        values.iter_mut().for_each(|value| resolve(value, known));
                    }
                    Action::Pop(_) | Action::Raw { .. } => {}
                }
                self.follow_known(known, &next);
            }
            self.blocks[block].steps = steps;
            if let Some(question) = &mut self.blocks[block].question {
                resolve(question, known);
            }
        }
    }

    /// The registers that hold something at the start: the arguments of the function.
    pub fn used_at_start(&self) -> Places {
        let live = self.find_used(false);
        let first = self.order.first();
        first.map_or(0, |&block| self.used_before(block, live[block], false))
    }

    /// The registers whose values are needed at the start of each block.
    pub fn needed_at_start(&self) -> Vec<Places> {
        let at_end = self.find_used(false);
        let blocks = at_end.iter().enumerate();
        blocks
            .map(|(block, &used)| self.used_before(block, used, false))
            .collect()
    }

    /// Registers that were written since the last call are taken as its arguments. If it is known
    /// how many it takes, those that the function got itself and passes on are found too.
    fn guess_arguments(&mut self, before: &[Vec<usize>]) {
        let count = self.blocks.len();
        let all = self.rules.arguments;
        // Written since the last call, and holding anything that a function can use.
        let mut at_end = vec![(0_u128, 0_u128); count];
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &block in self.order {
                let is_first = self.order.first() == Some(&block);
                let at_start = (0, if is_first { bits(all) } else { 0 });
                let (mut written, mut filled) =
                    before[block].iter().fold(at_start, |sum, &from| {
                        (sum.0 | at_end[from].0, sum.1 | at_end[from].1)
                    });
                for step in &mut self.blocks[block].steps {
                    match &mut step.action {
                        Action::Call {
                            arguments,
                            count,
                            keeps_all: false,
                            ..
                        } => {
                            // The number is that of 32-bit programs, where long values count twice.
                            // So it is only the most that is possible.
                            let (from, most) = match count {
                                Some(count) => (filled, usize::from(*count)),
                                None => (written, all.len()),
                            };
                            let possible = &all[..most.min(all.len())];
                            let last = possible.iter().rposition(|&r| from >> r & 1 == 1);
                            let used = &possible[..last.map_or(0, |last| last + 1)];
                            *arguments = used.iter().map(|&place| register(place)).collect();
                            (written, filled) = (0, 0);
                        }
                        action => {
                            written |= written_by(action);
                            filled |= written_by(action);
                        }
                    }
                }
                // What a `switch` needs to find its case is no argument.
                if self.ways[block].len() > 2 {
                    written = 0;
                }
                has_changed |= at_end[block] != (written, filled);
                at_end[block] = (written, filled);
            }
        }
    }

    /// Which registers a call may change.
    pub fn changed(&self, keeps_all: bool) -> Places {
        if keeps_all { 0 } else { self.rules.changed }
    }

    /// Numbers and stack addresses in registers at the start of each block, on every way there.
    pub fn find_known(&self) -> Vec<Known> {
        let mut at_start: Vec<Option<Known>> = vec![None; self.blocks.len()];
        if let Some(&first) = self.order.first() {
            let mut known = Known::default();
            known[RSP as usize] = Some(Value::Stack(0));
            at_start[first] = Some(known);
        }
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &block in self.order {
                let Some(mut known) = at_start[block].clone() else {
                    continue;
                };
                for step in &self.blocks[block].steps {
                    self.follow_known(&mut known, &step.action);
                }
                for &next in &self.ways[block] {
                    match &mut at_start[next] {
                        Some(there) => {
                            for (there, here) in there.iter_mut().zip(&known) {
                                if there.is_some() && there != here {
                                    *there = None;
                                    has_changed = true;
                                }
                            }
                        }
                        nothing => {
                            *nothing = Some(known.clone());
                            has_changed = true;
                        }
                    }
                }
            }
        }
        at_start
            .into_iter()
            .map(Option::unwrap_or_default)
            .collect()
    }

    pub fn follow_known(&self, known: &mut Known, action: &Action) {
        let mut forget = |places: Places| {
            for (place, value) in known.iter_mut().enumerate() {
                if places >> place & 1 == 1 {
                    *value = None;
                }
            }
        };
        match action {
            Action::Set(Variable::Register(place), value) if *place < XMM0 => {
                let value = value.clone().replace(&|variable| match variable {
                    Variable::Register(place) => known.get(place as usize).cloned().flatten(),
                    Variable::Flag(_) => None,
                });
                let is_simple = matches!(value, Value::Number(_) | Value::Stack(_));
                known[*place as usize] = is_simple.then_some(value);
            }
            Action::Call {
                keeps_all, stack, ..
            } => {
                let (top, size) = (known[RSP as usize].clone(), known[RAX as usize].clone());
                let (top, base) = after_call(*stack, top, size);
                let mut forget = |places: Places| {
                    for (place, value) in known.iter_mut().enumerate() {
                        if places >> place & 1 == 1 {
                            *value = None;
                        }
                    }
                };
                forget(self.changed(*keeps_all));
                if !self.is_64_bit {
                    known[RSP as usize] = top;
                }
                if let Stack::Frame { .. } = stack {
                    known[RBP as usize] = base;
                }
            }
            Action::Do { .. } | Action::Say { .. } | Action::Raw { .. } => {
                forget(written_by(action));
            }
            Action::Pop(place) => {
                forget(1 << place);
                known[RSP as usize] = known[RSP as usize].take().map(|top| moved(top, 4));
            }
            Action::Push(_) => {
                known[RSP as usize] = known[RSP as usize].take().map(|top| moved(top, -4));
            }
            _ => {}
        }
    }

    /// The registers whose values are still needed at the end of each block. `is_careful`: calls
    /// may use arguments that are not known.
    pub fn find_used(&self, is_careful: bool) -> Vec<Places> {
        let mut at_start = vec![0_u128; self.blocks.len()];
        let mut at_end = vec![0_u128; self.blocks.len()];
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &block in self.order.iter().rev() {
                at_end[block] = self.ways[block]
                    .iter()
                    .fold(0, |sum, &next| sum | at_start[next]);
                let used = self.used_before(block, at_end[block], is_careful);
                has_changed |= used != at_start[block];
                at_start[block] = used;
            }
        }
        at_end
    }

    fn used_before(&self, block: usize, mut used: Places, is_careful: bool) -> Places {
        used |= self.blocks[block].question.as_ref().map_or(0, registers_in);
        for step in self.blocks[block].steps.iter().rev() {
            used = self.used_by(&step.action, used, is_careful);
        }
        used
    }

    /// The registers that are needed before an action, if `used` are needed after it.
    pub fn used_by(&self, action: &Action, used: Places, is_careful: bool) -> Places {
        let unknown = if is_careful { self.rules.given } else { 0 };
        match action {
            Action::Set(Variable::Register(place), value) => {
                used & !(1 << place) | registers_in(value)
            }
            Action::Set(Variable::Flag(_), value) => used | registers_in(value),
            Action::Write { place, value, .. } => used | registers_in(place) | registers_in(value),
            Action::Call {
                target,
                arguments,
                keeps_all,
                stack,
                count,
                ..
            } => {
                // A function that leaves its arguments on the stack takes none in registers.
                let is_on_stack =
                    *stack == Stack::Cleans(0) && count.is_some_and(|count| count > 0);
                let unknown = match is_on_stack && !self.is_64_bit {
                    true => 0,
                    false => unknown,
                };
                // In 64-bit programs, registers that were written are among the arguments already.
                let unknown = unknown
                    & if self.is_64_bit {
                        !bits(self.rules.arguments)
                    } else {
                        ALL
                    };
                let used = used & !self.changed(*keeps_all) | 1 << RSP;
                let shown = arguments
                    .iter()
                    .fold(0, |sum, value| sum | registers_in(value));
                // The helpers that take a part of the stack get its size in a register.
                let is_helper = *keeps_all || *stack == Stack::Takes;
                let helper = if is_helper { 1 << self.rules.taken } else { 0 };
                used | shown | unknown | helper | registers_of(target)
            }
            Action::Push(value) => used | registers_in(value) | 1 << RSP,
            Action::Pop(place) => used & !(1 << place) | 1 << RSP,
            Action::Return(value) => {
                let is_hidden = is_careful && !self.gives_decimal;
                registers_in(value) | if is_hidden { self.rules.results } else { 0 }
            }
            Action::LeaveIf(question, target) => {
                used | registers_in(question) | registers_of(target) | unknown
            }
            Action::Jump(value) => {
                let rest = if is_careful { ALL } else { 0 };
                used | registers_in(value) | rest
            }
            Action::Do { values, .. } | Action::Say { values, .. } => {
                let read = values
                    .iter()
                    .fold(0, |sum, value| sum | registers_in(value));
                used & !written_by(action) | read
            }
            Action::Raw { reads, .. } => used | reads,
        }
    }

    /// Finds out how many bytes of arguments the calls remove from which this is not known, in a
    /// 32-bit program. The first idea is that they take everything that was pushed. It only counts
    /// if the stack is then where it must be each time the function returns.
    fn find_cleaned(&mut self, before: &[Vec<usize>]) {
        let written = self.find_written(before);
        let mut changed = Vec::new();
        let mut saved = HashSet::new();
        for &block in self.order {
            let mut written = written[block];
            let mut pushed = 0_usize;
            for place in 0..self.blocks[block].steps.len() {
                let next = cleaned_after(&self.blocks[block].steps[place + 1..]);
                let action = &mut self.blocks[block].steps[place].action;
                match action {
                    Action::Push(_) if !saves(action, written) => pushed += 1,
                    Action::Push(_) => saved.extend([(block, place)]),
                    Action::Pop(_) => pushed = pushed.saturating_sub(1),
                    Action::Call { stack, .. } => {
                        if *stack == Stack::Unknown {
                            let size = if next.is_some() { 0 } else { pushed * 4 };
                            *stack = Stack::Cleans(size.try_into().unwrap_or(0));
                            changed.push((block, place));
                        }
                        pushed = match stack {
                            Stack::Cleans(size) => pushed.saturating_sub(usize::from(*size) / 4),
                            _ => 0,
                        };
                    }
                    action => {
                        let by = near_top_of(action).filter(|&by| by > 0);
                        pushed -= by.map_or(0, |by| (by / 4) as usize).min(pushed);
                    }
                }
                written |= written_by(&self.blocks[block].steps[place].action);
            }
        }
        if !changed.is_empty() && !self.returns_well(&saved) {
            for (block, place) in changed {
                if let Action::Call { stack, .. } = &mut self.blocks[block].steps[place].action {
                    *stack = Stack::Unknown;
                }
            }
        }
    }

    /// Whether the top of the stack is known to be where it was at the start, each time the
    /// function returns, and where the saved registers are, each time they are fetched. `saved`:
    /// the steps that save them.
    fn returns_well(&self, saved: &HashSet<(usize, usize)>) -> bool {
        let mut known = self.find_known();
        let mut places = HashSet::new();
        for &block in self.order {
            let mut known = known[block].clone();
            for (place, step) in self.blocks[block].steps.iter().enumerate() {
                self.follow_known(&mut known, &step.action);
                if let (Action::Push(value), true) = (&step.action, saved.contains(&(block, place)))
                    && let Some(Value::Stack(top)) = known[RSP as usize]
                {
                    places.insert((registers_in(value), top));
                }
            }
        }

        let mut returns = false;
        for &block in self.order {
            let known = &mut known[block];
            let steps = &self.blocks[block].steps;
            let mut is_checked = false;
            for (place, step) in steps.iter().enumerate() {
                let top = match known[RSP as usize] {
                    Some(Value::Stack(top)) => Some(top),
                    _ => None,
                };
                match &step.action {
                    Action::Pop(register) if places.iter().any(|p| p.0 == 1 << register) => {
                        is_checked = true;
                        if !top.is_some_and(|top| places.contains(&(1 << register, top))) {
                            return false;
                        }
                    }
                    // This puts the top where it belongs, so the return would be right in any
                    // case. Only the registers before it can tell.
                    Action::Set(Variable::Register(RSP), value)
                        if near_top(value).is_none() && !is_checked =>
                    {
                        return false;
                    }
                    _ => {}
                }
                let next = steps.get(place + 1).map(|step| &step.action);
                // A call before a return can be a jump to another function, which returns for
                // this one. Then it starts where this one did.
                let is_way_out = match (&step.action, next) {
                    (Action::Call { .. }, Some(Action::Return(_))) => {
                        steps[place + 1].address == step.address
                    }
                    (Action::Return(_), _) => {
                        place == 0 || steps[place - 1].address != step.address
                    }
                    _ => false,
                };
                if is_way_out {
                    returns = true;
                    if known[RSP as usize] != Some(Value::Stack(0)) {
                        return false;
                    }
                }
                self.follow_known(known, &step.action);
            }
        }
        returns
    }

    /// The registers that were written on any way to the start of each block.
    pub fn find_written(&self, before: &[Vec<usize>]) -> Vec<Places> {
        let mut at_start = vec![0_u128; self.blocks.len()];
        let mut at_end = vec![0_u128; self.blocks.len()];
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &block in self.order {
                let ways = before[block].iter();
                at_start[block] = ways.fold(0, |sum, &from| sum | at_end[from]);
                let steps = self.blocks[block].steps.iter();
                let written = steps.fold(at_start[block], |sum, s| sum | written_by(&s.action));
                has_changed |= at_end[block] != written;
                at_end[block] = written;
            }
        }
        at_start
    }

    /// Puts values into the steps that use them.
    fn move_values(&mut self, before: &[Vec<usize>], known: Vec<Known>) {
        let at_end = self.find_used(true);
        let looked_at = self.find_looked_at();
        let written = self.find_written(before);
        let mut ends: Vec<Vec<(Variable, Value)>> = vec![Vec::new(); self.blocks.len()];
        for &block in self.order {
            // With only one way to come here, what was known there is still true.
            let mut values = match before[block][..] {
                [only] if only != block && Some(&block) != self.order.first() => {
                    let values = ends[only].iter();
                    let can_repeat = |(variable, value): &&(Variable, Value)| {
                        (is_simple(value) || matches!(variable, Variable::Flag(_)))
                            && !value.mentions(*variable)
                    };
                    values.filter(can_repeat).cloned().collect()
                }
                _ => Vec::new(),
            };
            for (place, value) in known[block].iter().enumerate() {
                if let Some(value) = value {
                    let variable = Variable::Register(place as u8);
                    values.retain(|(other, _)| *other != variable);
                    values.push((variable, value.clone()));
                }
            }

            let can_move = self.find_single_uses(block, at_end[block]);
            let Block { steps, question } = std::mem::take(&mut self.blocks[block]);
            let mut mover = Mover {
                values,
                quotients: Vec::new(),
                pushes: Pushes::default(),
                looked_at: &looked_at,
                rules: self.rules,
                given: Vec::new(),
                removed: vec![false; steps.len()],
                own: Vec::new(),
                shown: Vec::new(),
                left_out: 0,
            };
            let mut new = Vec::with_capacity(steps.len());
            let mut written = written[block];
            for (place, step) in steps.iter().enumerate() {
                if !self.is_64_bit {
                    values_in(&step.action)
                        .filter(|_| near_top_of(&step.action).is_none())
                        .for_each(|value| mover.notice(value));
                }
                let action = self.move_into(&mut mover, &steps, place, can_move[place]);
                let is_saved = saves(&step.action, written);
                written |= written_by(&step.action);
                match &action {
                    Action::Push(value) => {
                        // A value from the place that is written now cannot be read there again.
                        let is_lost = reads_place(value, mover.known(RSP).as_ref());
                        let value = (!is_lost).then(|| value.clone());
                        mover.pushes.add(place, value, is_saved);
                    }
                    Action::Write {
                        place: Value::Stack(slot),
                        value,
                        ..
                    } if self.is_64_bit && !is_looked_at(&looked_at, *slot, 8) => {
                        mover.given.retain(|(_, other, _)| other != slot);
                        mover.given.push((place, *slot, value.clone()));
                    }
                    Action::Write {
                        place: there,
                        value,
                        size,
                    } if !self.is_64_bit => {
                        if let Some(distance) = mover.distance(there) {
                            // As with `push`: the old value cannot be read there again.
                            let is_lost = reads_place(value, Some(there));
                            let value = (!is_lost).then_some(value);
                            mover.pushes.write(place, distance, *size, value);
                        }
                    }
                    _ => {}
                }
                new.push((place, action));
                // What `pop` does apart from filling its register.
                if matches!(step.action, Action::Pop(_))
                    && !matches!(new.last(), Some((_, Action::Pop(_))))
                {
                    new.push((place, move_stack(4)));
                }
            }
            let question = question.map(|question| mover.put(question));
            let new = new.into_iter().filter_map(|(place, action)| {
                let action = match mover.removed[place] {
                    false => action,
                    // The top of the stack still moves.
                    true if matches!(action, Action::Push(_)) => move_stack(-4),
                    true => return None,
                };
                let address = steps[place].address;
                Some(Step { address, action })
            });
            let new = new.collect();
            self.blocks[block] = Block {
                steps: new,
                question,
            };
            self.shown
                .extend(mover.shown.iter().map(|&step| steps[step].address));
            self.unsure |= mover.left_out;
            ends[block] = mover.values;
        }
    }

    fn move_into(&self, mover: &mut Mover, steps: &[Step], place: usize, can_move: bool) -> Action {
        let (step, after) = (&steps[place], &steps[place + 1..]);
        let target_of = |target: &Target, mover: &mut Mover| match target {
            Target::Place(address) => Target::Place(*address),
            Target::Value(value) => Target::Value(mover.put(value.clone())),
        };
        match &step.action {
            Action::Set(variable, value) => {
                let old = value;
                let value = mover.put(value.clone());
                if *variable == Variable::Register(RSP) {
                    let by = near_top(old).or_else(|| mover.distance(&value));
                    mover.pushes.shift(by);
                }
                mover.forget(|there| there.mentions(*variable), &[*variable]);
                let is_wanted = is_simple(&value) || can_move && value.length() <= LONGEST_VALUE;
                let is_own = value.mentions(*variable);
                if is_own {
                    mover.own.push((*variable, place));
                }
                // Steps with `push` and `pop` move the top of the stack too, without naming it.
                let can_move = can_move && *variable != Variable::Register(RSP);
                if is_wanted && (can_move || !is_own) {
                    mover.values.push((*variable, value.clone()));
                } else if !is_own && value.length() <= LONGEST_VALUE && is_quotient(&value) {
                    mover.quotients.push((*variable, value.clone()));
                }
                Action::Set(*variable, value)
            }
            Action::Write { size, place, value } => {
                let place = mover.put(place.clone());
                let value = mover.put(value.clone());
                mover.forget(
                    |there| there.has(|part| may_share(part, *size, &place)),
                    &[],
                );
                Action::Write {
                    size: *size,
                    place,
                    value,
                }
            }
            Action::Call {
                target,
                arguments,
                count,
                stack,
                keeps_all,
                has_result,
            } => {
                let target = target_of(target, mover);
                let most = count.map_or(usize::MAX, usize::from);
                let given = arguments.iter().cloned();
                let mut arguments: Vec<_> = given.map(|value| mover.put(value)).collect();
                if self.is_64_bit {
                    mover.take_given(&mut arguments, most);
                } else if arguments.is_empty() {
                    // A jump to another function gives it the arguments of this one. Before them
                    // is the address where it goes back to.
                    let is_jump = after.first().is_some_and(|next| {
                        next.address == step.address && matches!(next.action, Action::Return(_))
                    });
                    if !is_jump {
                        let cleaned = cleaned_after(after);
                        arguments = match (stack, cleaned) {
                            // Nobody removes the arguments here. Maybe a later step does.
                            (Stack::Cleans(0), None) => mover.take_pushed(None, most, true),
                            _ => mover.take_pushed(cleaned, most, false),
                        };
                    }
                    let first = if is_jump { 4 } else { 0 };
                    if let (Some(count), Some(Value::Stack(top))) = (count, mover.known(RSP)) {
                        for place in arguments.len()..usize::from(*count) {
                            let slot = top + first + place as i64 * 4;
                            arguments.push(read(4, Value::Stack(slot)));
                        }
                    }
                }
                let (top, size) = (mover.known(RSP), mover.known(RAX));
                let (top, base) = after_call(*stack, top, size);
                mover.forget_registers(self.changed(*keeps_all));
                if !keeps_all {
                    mover.forget(reads_memory, &[]);
                    mover.given.clear();
                }
                if let Stack::Frame { .. } = stack {
                    mover.forget_registers(1 << RBP);
                }
                if !self.is_64_bit {
                    mover.pushes.shift(match stack {
                        Stack::Cleans(size) => Some(i64::from(*size)),
                        _ => None,
                    });
                    let new = [(RSP, top), (RBP, base)].into_iter();
                    let new = new.filter_map(|(r, value)| Some((Variable::Register(r), value?)));
                    mover.values.extend(new);
                }
                Action::Call {
                    target,
                    arguments,
                    count: *count,
                    stack: *stack,
                    keeps_all: *keeps_all,
                    has_result: *has_result,
                }
            }
            Action::Push(value) => {
                let value = mover.put(value.clone());
                mover.move_top(-4);
                // Nothing else can point to a place that was not in use until now.
                let top = mover.known(RSP);
                mover.forget(|there| reads_place(there, top.as_ref()), &[]);
                Action::Push(value)
            }
            Action::Pop(place) => {
                let value = mover.take_fetched();
                mover.forget_registers(1 << place);
                mover.move_top(4);
                mover.pushes.shift(Some(4));
                let Some(value) = value else {
                    return Action::Pop(*place);
                };
                let variable = Variable::Register(*place);
                if is_simple(&value) && !value.mentions(variable) {
                    mover.values.push((variable, value.clone()));
                }
                Action::Set(variable, value)
            }
            Action::Return(value) => Action::Return(mover.put(value.clone())),
            Action::LeaveIf(question, target) => {
                let question = mover.put(question.clone());
                Action::LeaveIf(question, target_of(target, mover))
            }
            Action::Jump(value) => Action::Jump(mover.put(value.clone())),
            Action::Do {
                name,
                size,
                values,
                result,
            } => {
                let values = values.iter().cloned();
                let values = values.map(|value| mover.put(value)).collect();
                mover.forget_registers(written_by(&step.action));
                mover.forget(reads_memory, &[]);
                Action::Do {
                    name,
                    size: *size,
                    values,
                    result: *result,
                }
            }
            Action::Say {
                text,
                size,
                values,
                result,
                changes_memory,
            } => {
                let values = values.iter().cloned();
                let values = values
                    .map(|value| mover.put_simple(value, text.contains("{y")))
                    .collect();
                mover.forget_registers(written_by(&step.action));
                if *changes_memory {
                    mover.forget(reads_memory, &[]);
                }
                Action::Say {
                    text: text.clone(),
                    size: *size,
                    values,
                    result: *result,
                    changes_memory: *changes_memory,
                }
            }
            Action::Raw {
                writes,
                changes_memory,
                ..
            } => {
                mover.forget_registers(*writes);
                if *changes_memory {
                    mover.forget(reads_memory, &[]);
                }
                step.action.clone()
            }
        }
    }

    /// For each step: it sets a variable that only one later step in this block uses.
    fn find_single_uses(&self, block: usize, at_end: Places) -> Vec<bool> {
        let block = &self.blocks[block];
        // More than one use, or one that cannot be replaced, counts as many.
        const MANY: u32 = 2;
        let mut uses = [0_u32; PLACES as usize];
        for (place, uses) in uses.iter_mut().enumerate() {
            *uses = if at_end >> place & 1 == 1 { MANY } else { 0 };
        }
        let count = |uses: &mut [u32; PLACES as usize], value: &Value| {
            value.each(&mut |part| {
                if let Value::Variable(Variable::Register(place)) = part {
                    uses[*place as usize] += 1;
                }
                // Here nothing is put in.
                if let Value::Insert { whole, .. } = part {
                    for (place, uses) in uses.iter_mut().enumerate() {
                        if registers_in(whole) >> place & 1 == 1 {
                            *uses = MANY;
                        }
                    }
                }
            });
        };
        if let Some(question) = &block.question {
            count(&mut uses, question);
        }

        let mut single = vec![false; block.steps.len()];
        for (place, step) in block.steps.iter().enumerate().rev() {
            match &step.action {
                Action::Set(Variable::Register(register), value) => {
                    single[place] = uses[*register as usize] == 1;
                    uses[*register as usize] = 0;
                    count(&mut uses, value);
                }
                Action::Set(Variable::Flag(_), value) => {
                    single[place] = true;
                    count(&mut uses, value);
                }
                Action::Write { place, value, .. } => {
                    count(&mut uses, place);
                    count(&mut uses, value);
                }
                Action::Return(value) => {
                    count(&mut uses, value);
                    if !self.gives_decimal {
                        let results = uses.iter_mut().enumerate();
                        results
                            .filter(|(place, _)| self.rules.results >> place & 1 == 1)
                            .for_each(|(_, uses)| *uses = MANY);
                    }
                }
                Action::Push(value) | Action::Jump(value) => count(&mut uses, value),
                Action::Do { values, result, .. } | Action::Say { values, result, .. } => {
                    if let Some(result) = result {
                        uses[*result as usize] = 0;
                    }
                    values.iter().for_each(|value| count(&mut uses, value));
                }
                action => {
                    let hidden = match action {
                        Action::Call {
                            arguments, target, ..
                        } if self.is_64_bit => {
                            let shown: Vec<_> = arguments.iter().map(registers_in).collect();
                            let shown = shown.iter().fold(0, |sum, bits| sum | bits);
                            let all = self.used_by(action, 0, true);
                            all & !shown & !registers_of(target)
                        }
                        Action::Call { target, .. } => {
                            self.used_by(action, 0, true) & !registers_of(target)
                        }
                        action => self.used_by(action, 0, true),
                    };
                    let after = match action {
                        Action::Call { keeps_all, .. } => self.changed(*keeps_all),
                        Action::Pop(register) => 1 << register,
                        _ => 0,
                    };
                    for (register, uses) in uses.iter_mut().enumerate() {
                        if after >> register & 1 == 1 {
                            *uses = 0;
                        }
                        if hidden >> register & 1 == 1 {
                            *uses = MANY;
                        }
                    }
                    if let Action::Call {
                        arguments, target, ..
                    } = action
                    {
                        arguments.iter().for_each(|value| count(&mut uses, value));
                        if let Target::Value(value) = target {
                            count(&mut uses, value);
                        }
                    }
                }
            }
        }
        single
    }

    /// Removes steps that set a variable that nobody uses.
    fn remove_unused(&mut self) {
        let mut flags = HashSet::new();
        for &block in self.order {
            let block = &self.blocks[block];
            let steps = block.steps.iter().flat_map(|step| values_in(&step.action));
            for value in steps.chain(&block.question) {
                value.each(&mut |part| {
                    if let Value::Variable(Variable::Flag(asker)) = part {
                        flags.insert(*asker);
                    }
                });
            }
        }

        let at_end = self.find_used(true);
        for &block in self.order {
            let question = self.blocks[block].question.as_ref();
            let mut used = at_end[block] | question.map_or(0, registers_in);
            let mut steps = std::mem::take(&mut self.blocks[block].steps);
            steps.reverse();
            steps.retain_mut(|step| {
                let is_used = match &mut step.action {
                    Action::Set(Variable::Register(place), value) => {
                        let is_same = *value == register(*place)
                            || !self.is_64_bit && *value == cut(4, register(*place));
                        used >> *place & 1 == 1 && !is_same
                    }
                    Action::Set(Variable::Flag(asker), _) => flags.contains(asker),
                    Action::Call { has_result, .. } => {
                        *has_result = used >> RAX & 1 == 1;
                        true
                    }
                    Action::Do { result, .. } => {
                        *result = result.filter(|&place| used >> place & 1 == 1);
                        true
                    }
                    Action::Say {
                        result,
                        changes_memory,
                        ..
                    } => {
                        *result = result.filter(|&place| used >> place & 1 == 1);
                        result.is_some() || *changes_memory
                    }
                    _ => true,
                };
                if is_used {
                    used = self.used_by(&step.action, used, true);
                }
                is_used
            });
            steps.reverse();
            self.blocks[block].steps = steps;
        }
    }

    /// Functions save registers at their start and put them back at their end. For the reader this
    /// means nothing.
    fn remove_saved(&mut self, before: &[Vec<usize>]) {
        let Some(&first) = self.order.first() else {
            return;
        };
        if !before[first].is_empty() {
            return;
        }
        let written = self.find_written(before);
        let looked_at = self.find_looked_at();
        let mut left_out = 0;
        for &block in self.order {
            left_out |= self.remove_saved_in(block, block == first, written[block], &looked_at);
        }
        self.unsure |= left_out;
    }

    /// Compilers also save registers later, if a short way through the function does not need them.
    /// Arguments are only saved in the first block. `changed`: the registers that do not hold any
    /// more what they held at the start.
    fn remove_saved_in(
        &mut self,
        block: usize,
        is_first: bool,
        mut changed: Places,
        looked_at: &[(i64, i64)],
    ) -> Places {
        let mut saved = Vec::new();
        for (place, step) in self.blocks[block].steps.iter().enumerate() {
            match &step.action {
                Action::Write {
                    place: Value::Stack(slot),
                    value,
                    ..
                } if let Some(register) = saved_register(value)
                    && changed >> register & 1 == 0 =>
                {
                    let is_argument = is_first
                        && self.rules.arguments.contains(&register)
                        && (8..self.rules.first_on_stack).contains(slot);
                    if is_argument || self.changed(false) >> register & 1 == 0 {
                        saved.push((place, *slot));
                    }
                }
                Action::Set(Variable::Register(register), _) => changed |= 1 << register,
                Action::Call { keeps_all, .. } => changed |= self.changed(*keeps_all),
                action => changed |= written_by(action),
            }
        }
        saved.retain(|&(_, slot)| !is_looked_at(looked_at, slot, 8));
        let mut place = 0;
        let mut left_out = 0;
        self.blocks[block].steps.retain(|step| {
            place += 1;
            let is_saved = saved.iter().any(|&(saved, _)| saved == place - 1);
            if is_saved {
                left_out |= values_in(&step.action).fold(0, |sum, value| sum | registers_in(value));
            }
            !is_saved
        });
        left_out
    }

    /// Whether the address of a place on the stack is changed by an amount that is not known. It
    /// could then lead to any other place there.
    fn calculates_with_stack(&self) -> bool {
        let is_place = |value: &Value| matches!(value, Value::Stack(_));
        // The protection of Windows mixes a number with such an address. That leads nowhere.
        let is_moved = |part: &Value| match part {
            Value::Pair {
                operation, a, b, ..
            } => match operation {
                Operation::Add => is_place(a) || is_place(b),
                Operation::Subtract => is_place(a) && !is_place(b),
                _ => false,
            },
            _ => false,
        };
        let mut blocks = self.order.iter().map(|&block| &self.blocks[block]);
        blocks.any(|block| {
            let mut values = block.steps.iter().flat_map(|step| values_in(&step.action));
            values.any(|value| value.has(is_moved))
                || block.question.as_ref().is_some_and(|q| q.has(is_moved))
        })
    }

    /// The places on the stack that something looks at, or whose address is taken. Sorted.
    pub fn find_looked_at(&self) -> Vec<(i64, i64)> {
        let mut looked_at = Vec::new();
        let mut known = self.find_known();
        for &block in self.order {
            let known = &mut known[block];
            let block = &self.blocks[block];
            for step in &block.steps {
                if let Action::Write { place, value, .. } = &step.action {
                    look(value, known, &mut looked_at);
                    if !matches!(place, Value::Stack(_)) {
                        look(place, known, &mut looked_at);
                    }
                } else if !matches!(step.action, Action::Set(Variable::Register(RSP), _)) {
                    // Where the top of the stack is says nothing about what stands there.
                    values_in(&step.action).for_each(|value| look(value, known, &mut looked_at));
                }
                self.follow_known(known, &step.action);
            }
            if let Some(question) = &block.question {
                look(question, known, &mut looked_at);
            }
        }
        looked_at.sort_unstable();
        looked_at
    }
}

/// The register that a value is. Functions for ARM only save the lower half of the large ones.
fn saved_register(value: &Value) -> Option<u8> {
    match value {
        Value::Variable(Variable::Register(place)) => Some(*place),
        Value::Cut { size: 8, value } => match **value {
            Value::Variable(Variable::Register(place)) => Some(place),
            _ => None,
        },
        _ => None,
    }
}

/// The registers that an action puts something into. Calls keep those that are of interest here.
pub fn written_by(action: &Action) -> Places {
    match action {
        Action::Set(Variable::Register(place), _) | Action::Pop(place) => 1 << place,
        Action::Do { result, .. } | Action::Say { result, .. } => {
            result.map_or(0, |place| 1 << place)
        }
        Action::Raw { writes, .. } => *writes,
        _ => 0,
    }
}

struct Mover<'a> {
    values: Vec<(Variable, Value)>,
    /// Parts of divisions. They are used several times, so they only move if that makes a
    /// calculation shorter.
    quotients: Vec<(Variable, Value)>,
    /// Only in 32-bit programs.
    pushes: Pushes,
    /// The places on the stack that are used in the function.
    looked_at: &'a [(i64, i64)],
    rules: &'static Rules,
    /// What was written to places on the stack that this function does not look at. Step, place
    /// and value.
    given: Vec<(usize, i64, Value)>,
    removed: Vec<bool>,
    /// The steps that change a variable with its own old value, such as `x = -x`. If such a value
    /// moves to the one step that uses it, the old step must go: it would change `x` twice.
    own: Vec<(Variable, usize)>,
    /// The steps whose values are shown as arguments.
    shown: Vec<usize>,
    /// The registers that were only saved and fetched again.
    left_out: Places,
}

impl Mover<'_> {
    fn put(&mut self, value: Value) -> Value {
        let taken = RefCell::new(Vec::new());
        let value = value.replace(&|variable| {
            let value = self.value_of(variable)?;
            if value.mentions(variable) {
                taken.borrow_mut().push(variable);
            }
            Some(value)
        });
        for variable in taken.into_inner() {
            let mut own = self.own.iter().rev();
            if let Some(&(_, step)) = own.find(|(other, _)| *other == variable) {
                self.removed[step] = true;
            }
        }
        if self.quotients.is_empty() {
            return value;
        }
        let quotients = |variable| {
            let mut known = self.quotients.iter();
            Some(known.find(|(other, _)| *other == variable)?.1.clone())
        };
        let divided = value.clone().replace(&quotients);
        match divided.length() < value.length() {
            true => divided,
            false => value,
        }
    }

    /// The same for an instruction that is only described. A register with several numbers is not
    /// replaced by a calculation: the line says what its bytes mean. `is_long`: it uses more of
    /// them than are followed here.
    fn put_simple(&mut self, value: Value, is_long: bool) -> Value {
        let Value::Variable(Variable::Register(place)) = value else {
            return self.put(value);
        };
        if (XMM0..FS).contains(&place) {
            let next = self.look_up(value.clone());
            let is_simple = matches!(
                next,
                Value::Read { size: 16, .. } | Value::Variable(_) | Value::Number(_)
            );
            if is_long || !is_simple {
                return value;
            }
        }
        self.put(value)
    }

    /// What `put` would make of it.
    fn look_up(&self, value: Value) -> Value {
        value.replace(&|variable| self.value_of(variable))
    }

    fn value_of(&self, variable: Variable) -> Option<Value> {
        let mut values = self.values.iter();
        let (_, value) = values.find(|(other, _)| *other == variable)?;
        Some(value.clone())
    }

    /// Forgets values that are not true any more, and those of some variables.
    fn forget(&mut self, is_wrong: impl Fn(&Value) -> bool, variables: &[Variable]) {
        self.values
            .retain(|(variable, value)| !variables.contains(variable) && !is_wrong(value));
        self.quotients
            .retain(|(variable, value)| !variables.contains(variable) && !is_wrong(value));
        self.pushes.forget(&is_wrong);
        self.given.retain(|(_, _, value)| !is_wrong(value));
    }

    fn forget_registers(&mut self, places: Places) {
        self.forget(|value| registers_in(value) & places != 0, &[]);
        for values in [&mut self.values, &mut self.quotients] {
            values.retain(|(variable, _)| {
                !matches!(variable, Variable::Register(place) if places >> place & 1 == 1)
            });
        }
    }

    /// What a register holds, if it is a number or a place on the stack.
    fn known(&self, place: u8) -> Option<Value> {
        let mut values = self.values.iter();
        let (_, value) = values.find(|(other, _)| *other == Variable::Register(place))?;
        matches!(value, Value::Number(_) | Value::Stack(_)).then(|| value.clone())
    }

    /// Moves the top of the stack.
    fn move_top(&mut self, by: i64) {
        let top = Variable::Register(RSP);
        let known = self.values.iter().find(|(variable, _)| *variable == top);
        let new = known.map(|(_, value)| moved(value.clone(), by));
        self.forget_registers(1 << RSP);
        self.values.extend(new.map(|value| (top, value)));
    }

    /// The fifth argument of a call in a 64-bit program and those after it. They stand on the
    /// stack, above the space for the first four.
    fn take_given(&mut self, arguments: &mut Vec<Value>, most: usize) {
        let top = Value::Variable(Variable::Register(RSP));
        let in_registers = self.rules.arguments.len();
        // The address to go back to is not there yet.
        let first = self.rules.first_on_stack - 8;
        while (in_registers..most).contains(&arguments.len())
            && let Value::Stack(top) = self.look_up(top.clone())
        {
            let slot = top + first + (arguments.len() - in_registers) as i64 * 8;
            let Some(place) = self.given.iter().position(|given| given.1 == slot) else {
                break;
            };
            let (step, _, value) = self.given.remove(place);
            self.removed[step] = true;
            arguments.push(value);
        }
    }

    /// The values that were pushed last, for a call in a 32-bit program. `cleaned`: how many the
    /// program removes after it. `most`: more are not possible. `stays`: nobody removes them now.
    fn take_pushed(&mut self, cleaned: Option<usize>, most: usize, stays: bool) -> Vec<Value> {
        let count = cleaned.unwrap_or(usize::MAX).min(most);
        let top = match self.known(RSP) {
            Some(Value::Stack(top)) => Some(top),
            _ => None,
        };
        let taken = self.pushes.take(count, top.is_some());
        let values = taken.iter().enumerate().filter_map(|(place, pushed)| {
            let slot = top.map(|top| top + place as i64 * 4);
            let is_looked_at = slot.is_some_and(|slot| is_looked_at(self.looked_at, slot, 4));
            match &pushed.value {
                Some(value) => {
                    if stays || pushed.is_used || is_looked_at {
                        self.shown.extend(&pushed.steps);
                    } else {
                        pushed
                            .steps
                            .iter()
                            .for_each(|&step| self.removed[step] = true);
                    }
                    Some(value.clone())
                }
                None => slot.map(|slot| read(4, Value::Stack(slot))),
            }
        });
        let values = values.collect();
        if stays {
            self.pushes.give_back(taken.into_iter());
        }
        values
    }

    /// The value that `pop` fetches, if it is known.
    fn take_fetched(&mut self) -> Option<Value> {
        if let Some(pushed) = self.pushes.take_saved() {
            // Something else can read the place too, also after this if its value was moved.
            let is_read = matches!(self.known(RSP), Some(Value::Stack(top))
                if self.looked_at.binary_search(&(top, 4)).is_ok());
            if pushed.is_used || is_read {
                self.shown.extend(&pushed.steps);
            } else {
                self.left_out |= pushed.value.as_ref().map_or(0, registers_in);
                pushed
                    .steps
                    .iter()
                    .for_each(|&step| self.removed[step] = true);
            }
            return pushed.value;
        }
        self.pushes
            .has_value()
            .then(|| self.take_pushed(Some(1), 1, false).pop())?
    }

    /// How far a place on the stack is above the top.
    fn distance(&self, place: &Value) -> Option<i64> {
        match (place, self.known(RSP)) {
            (Value::Stack(place), Some(Value::Stack(top))) => Some(place - top),
            _ => near_top(place),
        }
    }

    /// Something uses a value. If it looks at what was pushed, that must stay where it is.
    fn notice(&mut self, value: &Value) {
        let mut seen = Vec::new();
        self.look_up(value.clone()).each(&mut |part| match part {
            Value::Read { size, place } => {
                let size = i64::from(*size);
                seen.extend(self.distance(place).map(|place| (place, size, true)));
            }
            part => seen.extend(self.distance(part).map(|place| (place, 1, false))),
        });
        for (distance, size, is_read) in seen {
            self.pushes.look(distance, size, is_read);
        }
    }
}

/// Where the top of the stack and the variables of the function are after a call in a 32-bit
/// program. `size`: what is known about `eax`.
fn after_call(
    stack: Stack,
    top: Option<Value>,
    size: Option<Value>,
) -> (Option<Value>, Option<Value>) {
    let Some(top) = top else {
        return (None, None);
    };
    match (stack, size) {
        (Stack::Cleans(size), _) => (Some(moved(top, size.into())), None),
        (Stack::Takes, Some(Value::Number(size))) => {
            (Some(moved(top, -((size & mask(4)) as i64))), None)
        }
        (Stack::Frame { base, top: after }, _) => (
            after.map(|after| moved(top.clone(), after)),
            Some(moved(top, base)),
        ),
        _ => (None, None),
    }
}

/// An address, some bytes further.
fn moved(place: Value, by: i64) -> Value {
    pair(Operation::Add, 4, place, Value::Number(by as u64 & mask(4)))
}

/// Short enough to be written several times.
fn is_simple(value: &Value) -> bool {
    match value {
        Value::Number(_) | Value::Decimal { .. } | Value::Stack(_) | Value::Variable(_) => true,
        Value::Cut { value, .. } => matches!(**value, Value::Variable(_)),
        _ => false,
    }
}

/// Something that a division is made of, or the division itself.
fn is_quotient(value: &Value) -> bool {
    value.has(|part| {
        matches!(
            part,
            Value::Pair {
                operation: Operation::MultiplyHigh
                    | Operation::SignedMultiplyHigh
                    | Operation::Divide
                    | Operation::SignedDivide,
                ..
            }
        ) || matches!(part, Value::Pair { operation: Operation::Multiply, size: 8, b, .. } if matches!(**b, Value::Number(_)))
    })
}

fn reads_memory(value: &Value) -> bool {
    value.has(|part| matches!(part, Value::Read { .. }))
}

/// Whether a value reads the 4 bytes at a place on the stack. If it is not known where that is,
/// any place on the stack counts.
fn reads_place(value: &Value, place: Option<&Value>) -> bool {
    value.has(|part| match (part, place) {
        (Value::Read { place: there, .. }, _) if !matches!(**there, Value::Stack(_)) => false,
        (_, Some(place)) => may_share(part, 4, place),
        (_, None) => matches!(part, Value::Read { .. }),
    })
}

/// Whether `part` reads something that a write to `place` may change.
fn may_share(part: &Value, size: u8, place: &Value) -> bool {
    let Value::Read {
        size: other_size,
        place: other,
    } = part
    else {
        return false;
    };
    let distance = match (&**other, place) {
        (Value::Stack(a), Value::Stack(b)) => a.wrapping_sub(*b),
        (Value::Number(a), Value::Number(b)) => a.wrapping_sub(*b) as i64,
        _ => return true,
    };
    distance < size.into() && distance > -i64::from(*other_size)
}

pub fn registers_in(value: &Value) -> Places {
    let mut registers = 0;
    value.each(&mut |part| {
        if let Value::Variable(Variable::Register(place)) = part {
            registers |= 1 << place;
        }
    });
    registers
}

fn registers_of(target: &Target) -> Places {
    match target {
        Target::Place(_) => 0,
        Target::Value(value) => registers_in(value),
    }
}

/// All values that an action uses.
pub fn values_in(action: &Action) -> impl Iterator<Item = &Value> {
    let (one, two, more): (Option<&Value>, Option<&Value>, &[Value]) = match action {
        Action::Set(_, value)
        | Action::Push(value)
        | Action::Return(value)
        | Action::Jump(value)
        | Action::LeaveIf(value, Target::Place(_)) => (Some(value), None, &[]),
        Action::LeaveIf(value, Target::Value(target)) => (Some(value), Some(target), &[]),
        Action::Write { place, value, .. } => (Some(place), Some(value), &[]),
        Action::Call {
            target, arguments, ..
        } => match target {
            Target::Place(_) => (None, None, arguments),
            Target::Value(value) => (Some(value), None, arguments),
        },
        Action::Do { values, .. } | Action::Say { values, .. } => (None, None, values),
        Action::Pop(_) | Action::Raw { .. } => (None, None, &[]),
    };
    one.into_iter().chain(two).chain(more)
}

/// Whether something looks at the bytes from this place on. At most 8 of them.
pub fn is_looked_at(places: &[(i64, i64)], slot: i64, size: i64) -> bool {
    let after = places.partition_point(|&(place, _)| place < slot + size);
    let mut near = places[..after].iter().rev();
    // Nothing is longer than 16 bytes.
    let mut near = near.by_ref().take_while(|&&(place, _)| place > slot - 16);
    near.any(|&(place, size)| place + size > slot)
}

/// Collects the places on the stack in a value, with the size that is looked at. Another register
/// can hold the address of such a place.
fn look(value: &Value, known: &Known, places: &mut Vec<(i64, i64)>) {
    let on_stack = |variable| match variable {
        Variable::Register(RSP) | Variable::Flag(_) => None,
        Variable::Register(place) => {
            let value = known.get(usize::from(place))?.as_ref()?;
            matches!(value, Value::Stack(_)).then(|| value.clone())
        }
    };
    value.each(&mut |part| match part {
        Value::Read { size, place } => match &**place {
            Value::Stack(slot) => places.push((*slot, (*size).into())),
            place if registers_in(place) != 0 => {
                if let Value::Stack(slot) = place.clone().replace(&on_stack) {
                    places.push((slot, (*size).into()));
                }
            }
            _ => {}
        },
        Value::Stack(slot) => places.push((*slot, 1)),
        _ => {}
    });
}
