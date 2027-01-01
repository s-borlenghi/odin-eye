//! Makes the steps of a function shorter without changing what they do.
//!
//! Values are put where they are used, what nobody uses is removed, and addresses on the stack are
//! followed. Calls are taken to keep the rules of Windows: which registers they may change, and
//! which ones hold the arguments.

use super::lift::{Action, Block, Step, Target};
use super::stack::Stack;
use super::structure::Ways;
use super::value::*;

/// The registers for the first arguments in 64-bit programs: rcx, rdx, r8, r9.
pub const ARGUMENTS: [u8; 4] = [RCX, RDX, 8, 9];
/// Registers that a 32-bit function must give back as they were: ebx, ebp, esi, edi. Before they are
/// written, their value is only saved and means nothing.
const SAVED: [u8; 4] = [3, RBP, 6, 7];
/// Longer calculations are not put into others.
const LONGEST_VALUE: usize = 24;

const fn bits(places: &[u8]) -> u64 {
    let mut bits = 0;
    let mut place = 0;
    while place < places.len() {
        bits |= 1 << places[place];
        place += 1;
    }
    bits
}

/// Registers that a called function may change.
const CHANGED_64: u64 = bits(&[RAX, RCX, RDX, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21]);
/// 32-bit functions often also remove their arguments from the stack.
const CHANGED_32: u64 = bits(&[RAX, RCX, RDX, RSP, 16, 17, 18, 19, 20, 21, 22, 23]);
const ARGUMENT_BITS: u64 = bits(&[RCX, RDX, 8, 9, 16, 17, 18, 19]);
/// Some helpers of the compiler get values in these.
const HELPER_BITS: u64 = bits(&[RAX, 10, 11]);
/// Large results are not shown at `return`.
const RESULT_BITS: u64 = bits(&[XMM0]);
const ALL: u64 = u64::MAX;

pub struct Flow<'a> {
    pub blocks: Vec<Block>,
    pub ways: &'a [Ways],
    pub order: &'a [usize],
    pub is_64_bit: bool,
}

/// What is known about registers: only numbers and addresses on the stack.
type Known = [Option<Value>; 16];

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
            self.find_cleaned(&before);
        }
        // What the first round makes simpler is a chance for the second one.
        for _ in 0..2 {
            let known = self.find_known();
            self.move_values(&before, known);
            self.remove_unused();
        }
        self.remove_saved(&before);
    }

    /// The registers that hold something at the start: the arguments of the function.
    pub fn used_at_start(&self) -> u64 {
        let live = self.find_used(false);
        let first = self.order.first();
        first.map_or(0, |&block| self.used_before(block, live[block], false))
    }

    /// Registers that were written since the last call are taken as its arguments. If it is known
    /// how many it takes, those that the function got itself and passes on are found too.
    fn guess_arguments(&mut self, before: &[Vec<usize>]) {
        let count = self.blocks.len();
        // Written since the last call, and holding anything that a function can use.
        let mut at_end = vec![(0_u64, 0_u64); count];
        let mut has_changed = true;
        while has_changed {
            has_changed = false;
            for &block in self.order {
                let is_first = self.order.first() == Some(&block);
                let at_start = (0, if is_first { bits(&ARGUMENTS) } else { 0 });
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
                                None => (written, ARGUMENTS.len()),
                            };
                            let possible = &ARGUMENTS[..most.min(ARGUMENTS.len())];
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
    fn changed(&self, keeps_all: bool) -> u64 {
        match (keeps_all, self.is_64_bit) {
            (true, _) => 0,
            (false, true) => CHANGED_64,
            (false, false) => CHANGED_32,
        }
    }

    /// Numbers and stack addresses in registers at the start of each block, on every way there.
    fn find_known(&self) -> Vec<Known> {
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

    fn follow_known(&self, known: &mut Known, action: &Action) {
        let mut forget = |places: u64| {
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
                let mut forget = |places: u64| {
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
            Action::Raw { writes, .. } => forget(*writes),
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
    fn find_used(&self, is_careful: bool) -> Vec<u64> {
        let mut at_start = vec![0_u64; self.blocks.len()];
        let mut at_end = vec![0_u64; self.blocks.len()];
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

    fn used_before(&self, block: usize, mut used: u64, is_careful: bool) -> u64 {
        used |= self.blocks[block].question.as_ref().map_or(0, registers_in);
        for step in self.blocks[block].steps.iter().rev() {
            used = self.used_by(&step.action, used, is_careful);
        }
        used
    }

    /// The registers that are needed before an action, if `used` are needed after it.
    fn used_by(&self, action: &Action, used: u64, is_careful: bool) -> u64 {
        let unknown = match self.is_64_bit && is_careful {
            true => ARGUMENT_BITS,
            // Some functions get arguments in registers in 32-bit programs too.
            false if is_careful => bits(&[RCX, RDX]),
            false => 0,
        };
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
                ..
            } => {
                // In 64-bit programs, registers that were written are among the arguments already.
                let unknown = unknown
                    & if self.is_64_bit {
                        !bits(&ARGUMENTS)
                    } else {
                        ALL
                    };
                let used = used & !self.changed(*keeps_all) | 1 << RSP;
                let shown = arguments
                    .iter()
                    .fold(0, |sum, value| sum | registers_in(value));
                let helper = if *keeps_all || is_careful && matches!(target, Target::Value(_)) {
                    HELPER_BITS
                } else {
                    0
                };
                used | shown | unknown | helper | registers_of(target)
            }
            Action::Push(value) => used | registers_in(value) | 1 << RSP,
            Action::Pop(place) => used & !(1 << place) | 1 << RSP,
            Action::Return(value) => registers_in(value) | if is_careful { RESULT_BITS } else { 0 },
            Action::LeaveIf(question, target) => {
                used | registers_in(question) | registers_of(target) | unknown
            }
            Action::Jump(value) => {
                let rest = if is_careful { ALL } else { 0 };
                used | registers_in(value) | rest
            }
            Action::Raw { reads, .. } => used | reads,
        }
    }

    /// Finds out how many bytes of arguments the calls remove from which this is not known, in a
    /// 32-bit program. The first idea is that they take everything that was pushed. It only counts
    /// if the stack is then where it must be each time the function returns.
    fn find_cleaned(&mut self, before: &[Vec<usize>]) {
        let moves_freely = |step: &Step| match &step.action {
            Action::Set(Variable::Register(RSP), value) => {
                let mut is_near = false;
                if let Value::Pair {
                    operation: Operation::Add,
                    a,
                    b,
                    ..
                } = value
                {
                    is_near =
                        a.mentions(Variable::Register(RSP)) && matches!(**b, Value::Number(_));
                }
                !is_near
            }
            _ => false,
        };
        let steps = || self.order.iter().flat_map(|&b| &self.blocks[b].steps);
        // With a fixed place for the variables the return would be right in any case.
        if steps().any(moves_freely) {
            return;
        }

        let written = self.find_written(before);
        let mut changed = Vec::new();
        for &block in self.order {
            let mut written = written[block];
            let mut pushed = 0_usize;
            for place in 0..self.blocks[block].steps.len() {
                let next = self.blocks[block].steps.get(place + 1);
                let next = next.and_then(|step| cleaned(&step.action));
                let action = &mut self.blocks[block].steps[place].action;
                match action {
                    Action::Push(_) if !saves(action, written) => pushed += 1,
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
                    action => pushed -= cleaned(action).unwrap_or(0).min(pushed),
                }
                written |= written_by(&self.blocks[block].steps[place].action);
            }
        }
        if !changed.is_empty() && !self.returns_well() {
            for (block, place) in changed {
                if let Action::Call { stack, .. } = &mut self.blocks[block].steps[place].action {
                    *stack = Stack::Unknown;
                }
            }
        }
    }

    /// Whether the top of the stack is known to be where it was at the start, each time the
    /// function returns.
    fn returns_well(&self) -> bool {
        let mut known = self.find_known();
        let mut returns = false;
        for &block in self.order {
            let known = &mut known[block];
            let steps = &self.blocks[block].steps;
            for (place, step) in steps.iter().enumerate() {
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
    fn find_written(&self, before: &[Vec<usize>]) -> Vec<u64> {
        let mut at_start = vec![0_u64; self.blocks.len()];
        let mut at_end = vec![0_u64; self.blocks.len()];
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
                        is_simple(value) || matches!(variable, Variable::Flag(_))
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
                pushed: Vec::new(),
                given: Vec::new(),
                removed: vec![false; steps.len()],
            };
            let mut new = Vec::with_capacity(steps.len());
            let mut written = written[block];
            for (place, step) in steps.iter().enumerate() {
                let action =
                    self.move_into(&mut mover, step, steps.get(place + 1), can_move[place]);
                let is_saved = saves(&step.action, written);
                written |= written_by(&step.action);
                match &action {
                    Action::Push(_) if is_saved => {}
                    Action::Push(value) => mover.pushed.push((place, value.clone())),
                    Action::Write {
                        place: Value::Stack(slot),
                        value,
                        ..
                    } if self.is_64_bit && !is_looked_at(&looked_at, *slot) => {
                        mover.given.retain(|(_, other, _)| other != slot);
                        mover.given.push((place, *slot, value.clone()));
                    }
                    _ => {}
                }
                new.push(Step {
                    address: step.address,
                    action,
                });
            }
            let mut removed = mover.removed.iter();
            new.retain(|_| !removed.next().copied().unwrap_or(false));
            let question = question.map(|question| mover.put(question));
            self.blocks[block] = Block {
                steps: new,
                question,
            };
            ends[block] = mover.values;
        }
    }

    fn move_into(
        &self,
        mover: &mut Mover,
        step: &Step,
        next: Option<&Step>,
        can_move: bool,
    ) -> Action {
        let target_of = |target: &Target, mover: &mut Mover| match target {
            Target::Place(address) => Target::Place(*address),
            Target::Value(value) => Target::Value(mover.put(value.clone())),
        };
        match &step.action {
            Action::Set(variable, value) => {
                let value = mover.put(value.clone());
                mover.forget(|there| there.mentions(*variable), &[*variable]);
                let is_wanted = is_simple(&value) || can_move && value.length() <= LONGEST_VALUE;
                if is_wanted && !value.mentions(*variable) {
                    mover.values.push((*variable, value.clone()));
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
                let arguments = if self.is_64_bit {
                    let arguments = arguments.iter().cloned();
                    let mut arguments = arguments.map(|value| mover.put(value)).collect();
                    mover.take_given(&mut arguments, most);
                    arguments
                } else if arguments.is_empty() {
                    mover.take_pushed(next, most)
                } else {
                    arguments.clone()
                };
                let (top, size) = (mover.known(RSP), mover.known(RAX));
                let (top, base) = after_call(*stack, top, size);
                mover.forget_registers(self.changed(*keeps_all));
                mover.forget(reads_memory, &[]);
                if let Stack::Frame { .. } = stack {
                    mover.forget_registers(1 << RBP);
                }
                if !self.is_64_bit {
                    let new = [(RSP, top), (RBP, base)].into_iter();
                    let new = new.filter_map(|(r, value)| Some((Variable::Register(r), value?)));
                    mover.values.extend(new);
                }
                mover.given.clear();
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
                mover.forget(reads_memory, &[]);
                Action::Push(value)
            }
            Action::Pop(place) => {
                mover.forget_registers(1 << place);
                mover.move_top(4);
                mover.pushed.pop();
                Action::Pop(*place)
            }
            Action::Return(value) => Action::Return(mover.put(value.clone())),
            Action::LeaveIf(question, target) => {
                let question = mover.put(question.clone());
                Action::LeaveIf(question, target_of(target, mover))
            }
            Action::Jump(value) => Action::Jump(mover.put(value.clone())),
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
    fn find_single_uses(&self, block: usize, at_end: u64) -> Vec<bool> {
        let block = &self.blocks[block];
        // More than one use, or one that cannot be replaced, counts as many.
        const MANY: u32 = 2;
        let mut uses = [0_u32; 64];
        for (place, uses) in uses.iter_mut().enumerate() {
            *uses = if at_end >> place & 1 == 1 { MANY } else { 0 };
        }
        let count = |uses: &mut [u32; 64], value: &Value| {
            value.each(&mut |part| {
                if let Value::Variable(Variable::Register(place)) = part {
                    uses[*place as usize] += 1;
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
                Action::Push(value) | Action::Return(value) | Action::Jump(value) => {
                    count(&mut uses, value);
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
        let mut flags = std::collections::HashSet::new();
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
                        used >> *place & 1 == 1 && *value != register(*place)
                    }
                    Action::Set(Variable::Flag(asker), _) => flags.contains(asker),
                    Action::Call { has_result, .. } => {
                        *has_result = used >> RAX & 1 == 1;
                        true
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
        let mut changed = 0;
        let mut saved = Vec::new();
        for (place, step) in self.blocks[first].steps.iter().enumerate() {
            match &step.action {
                Action::Write {
                    place: Value::Stack(slot),
                    value: Value::Variable(Variable::Register(register)),
                    ..
                } if changed >> register & 1 == 0 => {
                    let is_argument = ARGUMENTS.contains(register) && (8..0x28).contains(slot);
                    if is_argument || self.changed(false) >> register & 1 == 0 {
                        saved.push((place, *slot));
                    }
                }
                Action::Set(Variable::Register(register), _) => changed |= 1 << register,
                Action::Call { keeps_all, .. } => changed |= self.changed(*keeps_all),
                Action::Raw { writes, .. } => changed |= writes,
                _ => {}
            }
        }
        if !self.is_64_bit {
            self.remove_pushed(first);
            return;
        }

        let looked_at = self.find_looked_at();
        saved.retain(|&(_, slot)| !is_looked_at(&looked_at, slot));
        let mut place = 0;
        self.blocks[first].steps.retain(|_| {
            place += 1;
            !saved.iter().any(|&(saved, _)| saved == place - 1)
        });
    }

    /// The places on the stack that something looks at, or whose address is taken. Sorted.
    fn find_looked_at(&self) -> Vec<(i64, i64)> {
        let mut looked_at = Vec::new();
        for &block in self.order {
            let block = &self.blocks[block];
            for step in &block.steps {
                if let Action::Write { place, value, .. } = &step.action {
                    look(value, &mut looked_at);
                    if !matches!(place, Value::Stack(_)) {
                        look(place, &mut looked_at);
                    }
                    continue;
                }
                values_in(&step.action).for_each(|value| look(value, &mut looked_at));
            }
            if let Some(question) = &block.question {
                look(question, &mut looked_at);
            }
        }
        looked_at.sort_unstable();
        looked_at
    }

    /// The same for 32-bit programs: `push` at the start, `pop` directly before each `return`.
    fn remove_pushed(&mut self, first: usize) {
        for register_place in SAVED {
            let whole = cut(4, register(register_place));
            let steps = &self.blocks[first].steps;
            let start = steps
                .iter()
                .position(|step| step.action == Action::Push(whole.clone()));
            let Some(start) = start else { continue };
            let is_first = steps[..start].iter().all(|step| {
                !matches!(step.action, Action::Set(Variable::Register(place), _) if place == register_place)
            });
            let is_end = |steps: &[Step]| {
                steps.iter().all(|step| {
                    matches!(
                        step.action,
                        Action::Pop(_)
                            | Action::Return(_)
                            | Action::Set(Variable::Register(RSP), _)
                    )
                })
            };
            let is_pop = |step: &Step| step.action == Action::Pop(register_place);
            let mut pops = 0;
            let all_at_end = self.order.iter().all(|&block| {
                let steps = &self.blocks[block].steps;
                let returns = matches!(
                    steps.last(),
                    Some(Step {
                        action: Action::Return(_),
                        ..
                    })
                );
                let pop = steps.iter().position(is_pop);
                pops += usize::from(pop.is_some());
                match pop {
                    Some(pop) => returns && is_end(&steps[pop..]),
                    None => !returns,
                }
            });
            if is_first && all_at_end && pops > 0 {
                self.blocks[first].steps.remove(start);
                for &block in self.order {
                    self.blocks[block].steps.retain(|step| !is_pop(step));
                }
            }
        }
    }
}

/// The registers that an action puts something into. Calls keep those that are of interest here.
fn written_by(action: &Action) -> u64 {
    match action {
        Action::Set(Variable::Register(place), _) | Action::Pop(place) => 1 << place,
        Action::Raw { writes, .. } => *writes,
        _ => 0,
    }
}

/// Whether an action only saves a register that belongs to the function that called this one.
fn saves(action: &Action, written: u64) -> bool {
    matches!(action, Action::Push(value)
        if SAVED.iter().any(|&r| *value == cut(4, register(r)) && written >> r & 1 == 0))
}

/// How many arguments an instruction like `add esp, 8` removes.
fn cleaned(action: &Action) -> Option<usize> {
    let Action::Set(Variable::Register(RSP), Value::Pair { operation, b, .. }) = action else {
        return None;
    };
    match (operation, &**b) {
        // Large numbers are below zero and take more of the stack.
        (Operation::Add, Value::Number(size)) if *size < 1 << 31 => Some((size / 4) as usize),
        _ => None,
    }
}

struct Mover {
    values: Vec<(Variable, Value)>,
    /// What was pushed since the last call, with the place of the step.
    pushed: Vec<(usize, Value)>,
    /// What was written to places on the stack that this function does not look at. Step, place
    /// and value.
    given: Vec<(usize, i64, Value)>,
    removed: Vec<bool>,
}

impl Mover {
    fn put(&self, value: Value) -> Value {
        value.replace(&|variable| {
            let mut values = self.values.iter();
            let (_, value) = values.find(|(other, _)| *other == variable)?;
            Some(value.clone())
        })
    }

    /// Forgets values that are not true any more, and those of some variables.
    fn forget(&mut self, is_wrong: impl Fn(&Value) -> bool, variables: &[Variable]) {
        self.values
            .retain(|(variable, value)| !variables.contains(variable) && !is_wrong(value));
        if self.pushed.iter().any(|(_, value)| is_wrong(value)) {
            self.pushed.clear();
        }
        self.given.retain(|(_, _, value)| !is_wrong(value));
    }

    fn forget_registers(&mut self, places: u64) {
        self.forget(|value| registers_in(value) & places != 0, &[]);
        self.values.retain(|(variable, _)| {
            !matches!(variable, Variable::Register(place) if places >> place & 1 == 1)
        });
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
        while (ARGUMENTS.len()..most).contains(&arguments.len())
            && let Value::Stack(top) = self.put(top.clone())
        {
            let slot = top + arguments.len() as i64 * 8;
            let Some(place) = self.given.iter().position(|given| given.1 == slot) else {
                break;
            };
            let (step, _, value) = self.given.remove(place);
            self.removed[step] = true;
            arguments.push(value);
        }
    }

    /// The arguments of a call in a 32-bit program. If the stack is cleaned after it, this says
    /// how many there are. `most`: more are not possible.
    fn take_pushed(&mut self, next: Option<&Step>, most: usize) -> Vec<Value> {
        let cleaned = next.and_then(|step| cleaned(&step.action));
        // The others are for a later call.
        let count = self
            .pushed
            .len()
            .min(cleaned.unwrap_or(usize::MAX))
            .min(most);
        let taken = self.pushed.split_off(self.pushed.len() - count);
        let removed = &mut self.removed;
        let taken = taken.into_iter().rev();
        taken
            .map(|(place, value)| {
                removed[place] = true;
                value
            })
            .collect()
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
        Value::Number(_) | Value::Stack(_) | Value::Variable(_) => true,
        Value::Cut { value, .. } => matches!(**value, Value::Variable(_)),
        _ => false,
    }
}

fn reads_memory(value: &Value) -> bool {
    value.has(|part| matches!(part, Value::Read { .. }))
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

fn registers_in(value: &Value) -> u64 {
    let mut registers = 0;
    value.each(&mut |part| {
        if let Value::Variable(Variable::Register(place)) = part {
            registers |= 1 << place;
        }
    });
    registers
}

fn registers_of(target: &Target) -> u64 {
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
        Action::Pop(_) | Action::Raw { .. } => (None, None, &[]),
    };
    one.into_iter().chain(two).chain(more)
}

/// Whether something looks at the 8 bytes from this place on.
fn is_looked_at(places: &[(i64, i64)], slot: i64) -> bool {
    let after = places.partition_point(|&(place, _)| place < slot + 8);
    let mut near = places[..after].iter().rev();
    // Nothing is longer than 16 bytes.
    let mut near = near.by_ref().take_while(|&&(place, _)| place > slot - 16);
    near.any(|&(place, size)| place + size > slot)
}

/// Collects the places on the stack in a value, with the size that is looked at.
fn look(value: &Value, places: &mut Vec<(i64, i64)>) {
    value.each(&mut |part| match part {
        Value::Read { size, place } => {
            if let Value::Stack(slot) = **place {
                places.push((slot, (*size).into()));
            }
        }
        Value::Stack(slot) => places.push((*slot, 1)),
        _ => {}
    });
}
