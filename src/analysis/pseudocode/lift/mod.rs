//! Translates single instructions into calculations.
//!
//! What is not known here stays as it is, in `asm!`: better hard to read than wrong.

mod arm;
mod arm_wide;
mod decimals;
pub mod floats;
mod wide;

use std::collections::{HashMap, HashSet};

use iced_x86::{
    ConditionCode, FlowControl, Instruction, InstructionInfoFactory, Mnemonic, OpAccess, OpKind,
    Register,
};

use crate::analysis::Program;
use crate::analysis::code::listing::{Listing, instruction_at};
use crate::analysis::code::{Holder, Switch, targets};
use crate::analysis::pseudocode::calls::arguments::count_arguments;
use crate::analysis::pseudocode::calls::rules::Rules;
use crate::analysis::pseudocode::calls::stack::{Stack, behind_jumps, stack_after};
use crate::analysis::pseudocode::value::*;
use crate::pe::{Format, Kind};
use arm::lift_arm;
use decimals::{Needed, find_needed, is_large};
use floats::Floats;

/// How far back the instruction is looked for that answers a question.
const MOST_STEPS_BACK: usize = 16;

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// An address counted from the image base.
    Place(u32),
    Value(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Set(Variable, Value),
    Write {
        size: u8,
        place: Value,
        value: Value,
    },
    Call {
        target: Target,
        arguments: Vec<Value>,
        /// How many arguments it takes, if that is known.
        count: Option<u8>,
        /// Only used for 32-bit programs.
        stack: Stack,
        /// The function changes no register. Only the one that checks the stack is like that.
        keeps_all: bool,
        /// What it returns is used.
        has_result: bool,
    },
    /// Only in 32-bit programs, where arguments are given like this.
    Push(Value),
    Pop(u8),
    Return(Value),
    /// Leaves the function if the question is true.
    LeaveIf(Value, Target),
    /// Goes to an address that is only known when the program runs.
    Jump(Value),
    /// Something that the processor does in one go and Rust has no sign for. It is written like a
    /// call, and it can read and change memory.
    Do {
        name: &'static str,
        /// How many bytes each value in memory has.
        size: u8,
        values: Vec<Value>,
        /// The register that gets the answer, if that is used.
        result: Option<u8>,
    },
    /// An instruction without a calculation here, whose meaning is written in words. The places
    /// `{0}`, `{1}` and so on in the text stand for the values.
    Say {
        text: String,
        /// How many bytes the result has.
        size: u8,
        values: Vec<Value>,
        /// The register that gets the result. If nobody uses it, the step is left out, unless it
        /// changes memory.
        result: Option<u8>,
        changes_memory: bool,
    },
    /// An instruction that is not translated. Registers are bits: the first one is `rax`.
    Raw {
        text: String,
        reads: Places,
        writes: Places,
        changes_memory: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub address: u32,
    pub action: Action,
}

#[derive(Debug, Clone, Default)]
pub struct Block {
    pub steps: Vec<Step>,
    /// The question that decides which way is next.
    pub question: Option<Value>,
}

/// What the flags of the processor say after an instruction.
enum Decider {
    /// Compares two values of a size.
    Compare(u8, Value, Value),
    /// What the result looks like. `is_logic`: also whether it is above zero.
    Result {
        size: u8,
        value: Value,
        is_logic: bool,
    },
    /// The result of `neg`. It borrows unless it is zero.
    Negative(u8, Value),
    Bit(u8, Value, Value),
    /// Compares two decimal numbers. `is_checked`: the program asks on its own whether both are
    /// numbers.
    Decimal {
        size: u8,
        a: Value,
        b: Value,
        is_checked: bool,
    },
    Unknown,
}

/// Translates all blocks of a function. O(n) steps for n instructions. `count`: how many arguments
/// a function looks at, if nothing else tells how many it takes.
pub fn lift(program: &Program, listing: &Listing, count: &dyn Fn(u32) -> Option<u8>) -> Vec<Block> {
    if program.has_arm_code() {
        return lift_arm(program, listing);
    }
    let mut lifter = Lifter {
        program,
        word: program.header.kind.address_size() as u8,
        infos: InstructionInfoFactory::new(),
        steps: Vec::new(),
        address: 0,
        answered: HashSet::new(),
        habits: HashMap::new(),
        count,
        needed: Needed::ALL,
        height: None,
    };
    let lines = listing.lines.iter();
    let instructions: Vec<Option<Instruction>> = lines
        .map(|line| instruction_at(program, line.address))
        .collect();
    let needed = find_needed(listing, &instructions, rules_for(program));
    let floats: Floats = lifter.find_floats(listing, &instructions);
    let mut questions = find_questions(
        listing,
        |place| instructions[place].is_some(),
        |place| asked_code(instructions[place].as_ref()?),
        |place| instructions[place].is_none_or(|i| i.rflags_modified() != 0 || is_call(&i)),
    );
    let askers = questions.values().flatten();
    lifter.answered = askers.map(|&(asker, _)| asker).collect();
    // The number of a `switch` is remembered where it is used: the table can overwrite it.
    let mut numbers: HashMap<u32, Vec<&Switch>> = HashMap::new();
    for block in listing.blocks.iter().filter(|block| !block.ways.is_empty()) {
        let jump = listing.lines[block.end - 1].address;
        if let Some(switch) = program.code.switch_at(jump) {
            numbers.entry(switch.asks).or_default().push(switch);
        }
    }

    let mut blocks = Vec::new();
    for block in &listing.blocks {
        let mut question = None;
        for place in block.first..block.end {
            let Some(instruction) = &instructions[place] else {
                continue;
            };
            lifter.address = listing.lines[place].address;
            lifter.needed = needed.get(place).copied().unwrap_or(Needed::ALL);
            lifter.height = floats.height(place);
            let text = || {
                let parts = listing.lines[place].parts.iter();
                parts.map(|part| part.text.as_str()).collect::<String>()
            };

            for switch in numbers.remove(&lifter.address).unwrap_or_default() {
                if let Holder::Intel(number) = switch.number
                    && let Some(number) = lifter.register(number)
                {
                    lifter.answered.insert(switch.jump);
                    let flag = Variable::Flag(switch.jump);
                    lifter.add(Action::Set(flag, cut(4, number)));
                }
            }
            for known in lifter.answer_floats(place, &instructions[place..block.end], &questions) {
                questions.remove(&known);
            }
            let asked = questions.remove(&place).unwrap_or_default();
            // These answer with what the values are now, the others with their result.
            let is_before = matches!(
                instruction.mnemonic(),
                Mnemonic::Cmp
                    | Mnemonic::Sub
                    | Mnemonic::Test
                    | Mnemonic::Bt
                    | Mnemonic::Bts
                    | Mnemonic::Btr
                    | Mnemonic::Btc
                    | Mnemonic::Bsf
                    | Mnemonic::Bsr
                    | Mnemonic::Cmpxchg
            );
            if is_before {
                lifter.answer(instruction, &asked);
            }
            match instruction.flow_control() {
                FlowControl::ConditionalBranch => {
                    let asks = lifter.jump_question(instruction, &text);
                    if block.ways.len() == 2 {
                        question = Some(asks);
                    } else if let Some((to, _)) = lifter.near_targets(instruction) {
                        lifter.add(Action::LeaveIf(asks, Target::Place(to)));
                    }
                }
                FlowControl::UnconditionalBranch if !block.ways.is_empty() => {}
                FlowControl::IndirectBranch if lifter.answered.contains(&lifter.address) => {
                    question = Some(Value::Variable(Variable::Flag(lifter.address)));
                }
                FlowControl::UnconditionalBranch | FlowControl::IndirectBranch => {
                    lifter.jump_away(instruction, &text);
                }
                FlowControl::Return => lifter.add(Action::Return(lifter.result())),
                FlowControl::Call | FlowControl::IndirectCall => {
                    let next = instructions.get(place + 1).copied().flatten();
                    let effect = floats.effect(place);
                    if !lifter.take_floats(instruction, effect) {
                        lifter.call(instruction, next.as_ref(), &text);
                        lifter.give_float(effect);
                    }
                }
                // Compilers put this behind a call that never comes back. The end of the block
                // says the same.
                FlowControl::Interrupt
                    if instruction.mnemonic() == Mnemonic::Int3
                        && place + 1 == block.end
                        && block.ways.is_empty()
                        && place > block.first
                        && instructions[place - 1].as_ref().is_some_and(is_call) => {}
                _ => {
                    let before = &instructions[block.first..place];
                    let known = lifter.steps.len();
                    if lifter.translate(instruction, before).is_none() {
                        lifter.steps.truncate(known);
                        if lifter.describe(instruction).is_none() {
                            lifter.steps.truncate(known);
                            lifter.raw(instruction, text());
                        }
                    }
                }
            }
            if !is_before {
                lifter.answer(instruction, &asked);
            }
        }
        blocks.push(Block {
            steps: std::mem::take(&mut lifter.steps),
            question,
        });
    }
    blocks
}

/// For each instruction that sets flags, what is asked about them later, and where. `is_code`: a
/// line is an instruction. `asked`: what it wants to know from the flags.
pub fn find_questions<T: Copy>(
    listing: &Listing,
    is_code: impl Fn(usize) -> bool,
    asked: impl Fn(usize) -> Option<T>,
    sets_flags: impl Fn(usize) -> bool,
) -> HashMap<usize, Vec<(u32, T)>> {
    let mut before = vec![Vec::new(); listing.blocks.len()];
    for (place, block) in listing.blocks.iter().enumerate() {
        block.ways.iter().for_each(|way| before[way.to].push(place));
    }

    let mut questions: HashMap<usize, Vec<_>> = HashMap::new();
    // The instruction that decides at the end of each block, if it has one.
    let ends: Vec<Option<usize>> = listing
        .blocks
        .iter()
        .map(|block| {
            (block.first..block.end)
                .rev()
                .find(|&place| sets_flags(place))
        })
        .collect();
    for (number, block) in listing.blocks.iter().enumerate() {
        let mut decider = None;
        for place in (block.first..block.end).filter(|&place| is_code(place)) {
            if let Some(code) = asked(place) {
                let found = match decider {
                    Some(place) => vec![place],
                    None => find_deciders(&before, &ends, number),
                };
                let asker = (listing.lines[place].address, code);
                for place in found {
                    questions.entry(place).or_default().push(asker);
                }
            }
            if sets_flags(place) {
                decider = Some(place);
            }
        }
    }
    questions
}

/// The instructions in earlier blocks that set the flags last, on all ways to a block. None if
/// there is a way without one.
fn find_deciders(before: &[Vec<usize>], ends: &[Option<usize>], block: usize) -> Vec<usize> {
    let mut found = Vec::new();
    let mut seen = vec![block];
    let mut open = vec![block];
    while let Some(block) = open.pop() {
        // The function starts here, or too many blocks lead here.
        if block == 0 || before[block].is_empty() || seen.len() > MOST_STEPS_BACK {
            return Vec::new();
        }
        for &from in &before[block] {
            match ends[from] {
                Some(place) if found.contains(&place) => {}
                Some(place) => found.push(place),
                None if seen.contains(&from) => {}
                None => {
                    seen.push(from);
                    open.push(from);
                }
            }
        }
    }
    found
}

/// What an instruction wants to know from the flags.
fn asked_code(instruction: &Instruction) -> Option<ConditionCode> {
    match instruction.mnemonic() {
        Mnemonic::Adc | Mnemonic::Sbb => Some(ConditionCode::b),
        Mnemonic::Loope | Mnemonic::Loopne => None,
        Mnemonic::Fcmovb => Some(ConditionCode::b),
        Mnemonic::Fcmovnb => Some(ConditionCode::ae),
        Mnemonic::Fcmove => Some(ConditionCode::e),
        Mnemonic::Fcmovne => Some(ConditionCode::ne),
        Mnemonic::Fcmovbe => Some(ConditionCode::be),
        Mnemonic::Fcmovnbe => Some(ConditionCode::a),
        Mnemonic::Fcmovu => Some(ConditionCode::p),
        Mnemonic::Fcmovnu => Some(ConditionCode::np),
        _ => Some(instruction.condition_code()).filter(|&code| code != ConditionCode::None),
    }
}

pub fn is_call(instruction: &Instruction) -> bool {
    matches!(
        instruction.flow_control(),
        FlowControl::Call | FlowControl::IndirectCall
    )
}

impl Decider {
    fn ask(&self, code: ConditionCode) -> Option<Value> {
        use ConditionCode as Code;
        let zero = || Value::Number(0);
        match self {
            Decider::Compare(size, a, b) => {
                let operation = match code {
                    Code::e => Operation::Equal,
                    Code::ne => Operation::NotEqual,
                    Code::b => Operation::Less,
                    Code::ae => Operation::GreaterEqual,
                    Code::be => Operation::LessEqual,
                    Code::a => Operation::Greater,
                    Code::l => Operation::SignedLess,
                    Code::ge => Operation::SignedGreaterEqual,
                    Code::le => Operation::SignedLessEqual,
                    Code::g => Operation::SignedGreater,
                    Code::s | Code::ns => {
                        let value = pair(Operation::Subtract, *size, a.clone(), b.clone());
                        let result = Decider::Result {
                            size: *size,
                            value,
                            is_logic: false,
                        };
                        return result.ask(code);
                    }
                    _ => return None,
                };
                Some(pair(operation, *size, a.clone(), b.clone()))
            }
            Decider::Result {
                size,
                value,
                is_logic,
            } => {
                let operation = match (code, is_logic) {
                    // These never carry anything.
                    (Code::b, true) => return Some(zero()),
                    (Code::ae, true) => return Some(Value::Number(1)),
                    (Code::e, _) | (Code::be, true) => Operation::Equal,
                    (Code::ne, _) | (Code::a, true) => Operation::NotEqual,
                    (Code::s, _) | (Code::l, true) => Operation::SignedLess,
                    (Code::ns, _) | (Code::ge, true) => Operation::SignedGreaterEqual,
                    (Code::le, true) => Operation::SignedLessEqual,
                    (Code::g, true) => Operation::SignedGreater,
                    _ => return None,
                };
                Some(pair(operation, *size, value.clone(), zero()))
            }
            Decider::Negative(size, value) => {
                let code = match code {
                    Code::b => Code::ne,
                    Code::ae => Code::e,
                    code => code,
                };
                let result = Decider::Result {
                    size: *size,
                    value: value.clone(),
                    is_logic: false,
                };
                result.ask(code)
            }
            Decider::Bit(size, value, bit) => {
                let last = Value::Number(u64::from(*size) * 8 - 1);
                let bit = pair(Operation::And, *size, bit.clone(), last);
                let bit = pair(Operation::ShiftRight, *size, value.clone(), bit);
                let bit = pair(Operation::And, *size, bit, Value::Number(1));
                match code {
                    Code::b => Some(pair(Operation::NotEqual, *size, bit, zero())),
                    Code::ae => Some(pair(Operation::Equal, *size, bit, zero())),
                    _ => None,
                }
            }
            Decider::Decimal {
                size,
                a,
                b,
                is_checked,
            } => {
                let ask = |operation| pair(operation, *size, a.clone(), b.clone());
                // The flags for "less" and "equal" are also set if one side is no number.
                Some(match code {
                    Code::a => ask(Operation::DecimalGreater),
                    Code::ae => ask(Operation::DecimalGreaterEqual),
                    Code::b => opposite(ask(Operation::DecimalGreaterEqual)),
                    Code::be => opposite(ask(Operation::DecimalGreater)),
                    Code::p => ask(Operation::DecimalNone),
                    Code::np => opposite(ask(Operation::DecimalNone)),
                    Code::e if *is_checked => ask(Operation::DecimalEqual),
                    Code::ne if *is_checked => ask(Operation::DecimalNotEqual),
                    Code::e | Code::ne => {
                        let less = ask(Operation::DecimalLess);
                        let differs = pair(Operation::Or, 1, less, ask(Operation::DecimalGreater));
                        match code {
                            Code::e => opposite(differs),
                            _ => differs,
                        }
                    }
                    _ => return None,
                })
            }
            Decider::Unknown => None,
        }
    }
}

pub struct Lifter<'a> {
    pub program: &'a Program,
    /// The size of an address.
    word: u8,
    infos: InstructionInfoFactory,
    steps: Vec<Step>,
    address: u32,
    /// The instructions whose questions are answered by an earlier one.
    answered: HashSet<u32>,
    /// What is known about the functions that are called.
    habits: HashMap<u32, (Option<u8>, Stack)>,
    count: &'a dyn Fn(u32) -> Option<u8>,
    /// Which parts of the large registers are needed after this instruction.
    pub needed: Needed,
    /// How many of the older decimal numbers there are before this instruction.
    pub height: Option<u8>,
}

impl Lifter<'_> {
    pub fn add(&mut self, action: Action) {
        self.steps.push(Step {
            address: self.address,
            action,
        });
    }

    pub fn set(&mut self, place: u8, value: Value) {
        // Windows functions start with `mov edi, edi`, which does nothing in 32-bit programs.
        if self.word == 4 && value == cut(4, register(place)) {
            return;
        }
        self.add(Action::Set(Variable::Register(place), value));
    }

    /// A register, as long as an address is.
    fn word(&self, place: u8) -> Value {
        cut(self.word, register(place))
    }

    /// Whether an address has 8 bytes.
    pub fn is_long(&self) -> bool {
        self.word == 8
    }

    /// The register with the result of a function. A decimal number that is left over is one.
    fn result(&self) -> Value {
        match self.height {
            Some(1) => register(FLOAT),
            _ => self.word(RAX),
        }
    }

    /// The answer about two decimal numbers.
    pub fn ask_decimal(
        &self,
        a: &Value,
        b: &Value,
        asker: u32,
        code: ConditionCode,
        asked: &[(u32, ConditionCode)],
    ) -> Option<Value> {
        let decider = Decider::Decimal {
            size: 8,
            a: a.clone(),
            b: b.clone(),
            is_checked: self.is_checked(asker, asked),
        };
        decider.ask(code)
    }

    fn sum(&self, a: Value, b: Value) -> Value {
        pair(Operation::Add, self.word, a, b)
    }

    fn move_stack(&mut self, by: i64) {
        let number = Value::Number(by as u64 & mask(self.word));
        self.set(RSP, self.sum(self.word(RSP), number));
    }

    fn answer(&mut self, instruction: &Instruction, asked: &[(u32, ConditionCode)]) {
        if asked.is_empty() {
            return;
        }
        let mut decider = self.decider(instruction);
        for &(asker, code) in asked {
            if let Decider::Decimal { is_checked, .. } = &mut decider {
                *is_checked = self.is_checked(asker, asked);
            }
            if let Some(answer) = decider.ask(code) {
                self.add(Action::Set(Variable::Flag(asker), answer));
            } else {
                let name = flags_text(code);
                self.add(Action::Set(Variable::Flag(asker), Value::Unknown(name)));
            }
        }
    }

    /// Whether a jump about equal decimal numbers stands beside one that catches those that are no
    /// numbers. Together they ask for `==` or `!=` as Rust means it.
    fn is_checked(&self, asker: u32, asked: &[(u32, ConditionCode)]) -> bool {
        let Some(jump) = instruction_at(self.program, asker) else {
            return false;
        };
        let after = asker.wrapping_add(jump.len() as u32);
        asked.iter().any(|&(other, _)| {
            let Some(check) = instruction_at(self.program, other) else {
                return false;
            };
            let is_before = other.wrapping_add(check.len() as u32) == asker;
            // `jne` and `jp` to the same place.
            let is_behind = other == after
                && jump.mnemonic() == Mnemonic::Jne
                && jump.near_branch_target() == check.near_branch_target();
            check.mnemonic() == Mnemonic::Jp && (is_before || is_behind)
        })
    }

    /// The answer that an earlier instruction has prepared for this one.
    pub fn question(&self, instruction: &Instruction) -> Value {
        if !self.answered.contains(&self.address) {
            let code = asked_code(instruction).unwrap_or(ConditionCode::None);
            return Value::Unknown(flags_text(code));
        }
        Value::Variable(Variable::Flag(self.address))
    }

    fn jump_question(&mut self, instruction: &Instruction, text: &dyn Fn() -> String) -> Value {
        let size = match instruction.mnemonic() {
            Mnemonic::Jrcxz => 8,
            Mnemonic::Jecxz => 4,
            Mnemonic::Jcxz => 2,
            Mnemonic::Loop => self.word,
            Mnemonic::Loope | Mnemonic::Loopne => {
                self.raw(instruction, text());
                return Value::Unknown(format!("jumps({:?})", text()));
            }
            _ => return self.question(instruction),
        };
        if instruction.mnemonic() == Mnemonic::Loop {
            let less = self.sum(self.word(RCX), Value::Number(mask(self.word)));
            self.set(RCX, less);
            return pair(Operation::NotEqual, size, self.word(RCX), Value::Number(0));
        }
        let count = cut(size, register(RCX));
        pair(Operation::Equal, size, count, Value::Number(0))
    }

    /// Where a jump or call leads, if that is written in the instruction.
    pub fn near_targets(&self, instruction: &Instruction) -> Option<(u32, bool)> {
        let header = &self.program.header;
        let (address, _) = targets(instruction, header.image_base, header.kind).next()?;
        let is_table = instruction.memory_index() != Register::None;
        let is_direct = instruction.op0_kind() != OpKind::Memory;
        (!is_table).then_some((address, is_direct))
    }

    fn target(&mut self, instruction: &Instruction) -> Option<Target> {
        if self.leads_to_dispatch(instruction) {
            return Some(Target::Value(self.word(RAX)));
        }
        match self.near_targets(instruction) {
            Some((address, false)) if self.program.pointers.contains_key(&address) => {
                let to = self.program.pointers.get(&address)?;
                Some(Target::Place(*to))
            }
            Some((address, is_direct)) if is_direct || self.program.name_of(address).is_some() => {
                Some(Target::Place(address))
            }
            _ => self.value(instruction, 0).map(Target::Value),
        }
    }

    /// Windows can check where a call goes to before it happens. Then the real target is in a
    /// register.
    fn leads_to_dispatch(&self, instruction: &Instruction) -> bool {
        self.near_targets(instruction).is_some_and(|(address, _)| {
            let place = behind_jumps(self.program, address);
            self.program.load_config.dispatches.contains(&place)
        })
    }

    /// This only checks the address in `rcx` and changes nothing.
    fn is_check(&self, target: &Target) -> bool {
        matches!(*target, Target::Place(address)
            if self.program.load_config.checks.contains(&behind_jumps(self.program, address)))
    }

    /// How many arguments a function takes, and what it does with the stack.
    fn habits(&mut self, target: &Target) -> (Option<u8>, Stack) {
        let Target::Place(address) = *target else {
            return (None, Stack::Unknown);
        };
        if let Some(&habits) = self.habits.get(&address) {
            return habits;
        }
        let name = self.program.name_of(behind_jumps(self.program, address));
        let count = name.and_then(|name| count_arguments(self.program.header.format, &name));
        let habits = match self.word {
            4 => match stack_after(self.program, address) {
                Stack::Cleans(size) if size > 0 => (Some((size / 4) as u8), Stack::Cleans(size)),
                stack => (count, stack),
            },
            _ => (count, Stack::Unknown),
        };
        self.habits.insert(address, habits);
        habits
    }

    /// A jump out of the function, or to a place that is not known.
    fn jump_away(&mut self, instruction: &Instruction, text: &dyn Fn() -> String) {
        match self.target(instruction) {
            None => self.raw(instruction, text()),
            Some(Target::Value(value)) if !self.leads_to_dispatch(instruction) => {
                self.add(Action::Jump(value));
            }
            Some(target) => {
                let (count, stack) = self.habits(&target);
                self.add(Action::Call {
                    count,
                    stack,
                    target,
                    arguments: Vec::new(),
                    keeps_all: false,
                    has_result: true,
                });
                self.add(Action::Return(self.result()));
            }
        }
    }

    fn call(
        &mut self,
        instruction: &Instruction,
        next: Option<&Instruction>,
        text: &dyn Fn() -> String,
    ) {
        // Before a function takes much of the stack, it lets another function check it.
        let keeps_all = self.word == 8
            && self.program.header.format == Format::Windows
            && next.is_some_and(|next| {
                next.mnemonic() == Mnemonic::Sub
                    && next.op0_register() == Register::RSP
                    && next.op1_register() == Register::RAX
            });
        match self.target(instruction) {
            Some(target) if self.is_check(&target) => self.add(Action::Call {
                count: Some(1),
                stack: Stack::Cleans(0),
                target,
                arguments: vec![self.word(RCX)],
                keeps_all: true,
                has_result: false,
            }),
            Some(target) => {
                let (mut count, stack) = self.habits(&target);
                // After most calls the program removes the arguments, and that tells how many.
                let is_cleaned = next.is_some_and(|next| {
                    let to = next.op0_register();
                    match next.mnemonic() {
                        Mnemonic::Add => to == Register::ESP,
                        Mnemonic::Pop => to == Register::ECX,
                        _ => false,
                    }
                });
                if let (None, Stack::Cleans(0), Target::Place(address), false) =
                    (count, stack, &target, is_cleaned)
                {
                    count = (self.count)(*address);
                }
                self.add(Action::Call {
                    count,
                    stack,
                    target,
                    arguments: Vec::new(),
                    keeps_all,
                    has_result: true,
                });
            }
            None => self.raw(instruction, text()),
        }
    }

    fn raw(&mut self, instruction: &Instruction, text: String) {
        let (reads, writes) = self.used(instruction);
        let info = self.infos.info(instruction);
        let changes = |access| {
            !matches!(
                access,
                OpAccess::None | OpAccess::Read | OpAccess::CondRead | OpAccess::NoMemAccess
            )
        };
        let changes_memory = info.used_memory().iter().any(|used| changes(used.access()))
            || is_call(instruction)
            || matches!(instruction.flow_control(), FlowControl::Interrupt);
        self.add(Action::Raw {
            text,
            reads,
            writes,
            changes_memory,
        });
    }

    /// The registers that an instruction reads and writes, as bits.
    pub fn used(&mut self, instruction: &Instruction) -> (Places, Places) {
        let (mut reads, mut writes) = (0, 0);
        for used in self.infos.info(instruction).used_registers() {
            let Some((place, _)) = place_of(used.register()) else {
                continue;
            };
            let bit = 1 << place;
            use OpAccess as Access;
            if !matches!(
                used.access(),
                Access::Write | Access::None | Access::NoMemAccess
            ) {
                reads |= bit;
            }
            if !matches!(
                used.access(),
                Access::Read | Access::CondRead | Access::None
            ) {
                writes |= bit;
            }
        }
        (reads, writes)
    }

    fn register(&self, name: Register) -> Option<Value> {
        let (place, shift) = place_of(name)?;
        let size = if matches!(place, FS | GS) {
            self.word
        } else {
            name.size() as u8
        };
        // `ah` is the second byte.
        let whole = pair(
            Operation::ShiftRight,
            8,
            register(place),
            Value::Number(shift.into()),
        );
        (size <= 16).then(|| cut(size, whole))
    }

    pub fn value(&self, instruction: &Instruction, operand: u32) -> Option<Value> {
        match instruction.op_kind(operand) {
            OpKind::Register => self.register(instruction.op_register(operand)),
            OpKind::Memory => {
                let (size, place) = (memory_size(instruction)?, self.place(instruction)?);
                let pointer = match place {
                    Value::Number(place) if size == self.word => self.pointer(place),
                    _ => None,
                };
                Some(pointer.unwrap_or_else(|| read(size, place)))
            }
            OpKind::Immediate8
            | OpKind::Immediate16
            | OpKind::Immediate32
            | OpKind::Immediate64
            | OpKind::Immediate8to16
            | OpKind::Immediate8to32
            | OpKind::Immediate8to64
            | OpKind::Immediate32to64 => {
                // The number is as long as the value that it is used with.
                let size = match instruction.op0_kind() {
                    OpKind::Register => instruction.op0_register().size() as u8,
                    OpKind::Memory => memory_size(instruction)?,
                    _ => self.word,
                };
                Some(Value::Number(instruction.immediate(operand) & mask(size)))
            }
            _ => None,
        }
    }

    /// The address that stands at a place that the program cannot change.
    fn pointer(&self, place: u64) -> Option<Value> {
        let base = self.program.header.image_base;
        let place = u32::try_from(place.checked_sub(base)?).ok()?;
        let to = self.program.pointers.get(&place)?;
        Some(Value::Number(base.wrapping_add((*to).into())))
    }

    /// The address that an instruction uses.
    pub fn place(&self, instruction: &Instruction) -> Option<Value> {
        let distance = Value::Number(instruction.memory_displacement64() & mask(self.word));
        if instruction.is_ip_rel_memory_operand() {
            return Some(distance);
        }
        let mut place = Value::Number(0);
        if matches!(instruction.memory_segment(), Register::FS | Register::GS) {
            place = self.register(instruction.memory_segment())?;
        }
        if instruction.memory_base() != Register::None {
            let base = self.register(instruction.memory_base())?;
            place = self.sum(place, base);
        }
        if instruction.memory_index() != Register::None {
            let index = cut(self.word, self.register(instruction.memory_index())?);
            let scale = Value::Number(instruction.memory_index_scale().into());
            let index = pair(Operation::Multiply, self.word, index, scale);
            place = self.sum(place, index);
        }
        Some(self.sum(place, distance))
    }

    /// Puts a value where the first operand is.
    pub fn store(&mut self, instruction: &Instruction, value: Value) -> Option<()> {
        if instruction.op0_kind() == OpKind::Memory {
            let size = memory_size(instruction)?;
            let place = self.place(instruction)?;
            let value = cut(size, value);
            self.add(Action::Write { size, place, value });
            return Some(());
        }
        let name = instruction.op0_register();
        let (place, shift) = place_of(name).filter(|(place, _)| ![FS, GS].contains(place))?;
        let size = name.size() as u8;
        let value = cut(size, value);
        match size {
            1 | 2 => self.set(place, insert(shift, size, register(place), value)),
            // Smaller parts leave the rest as it is, but these clear it.
            4 | 8 | 16 => self.set(place, value),
            _ => return None,
        }
        Some(())
    }

    fn decider(&self, instruction: &Instruction) -> Decider {
        self.find_decider(instruction).unwrap_or(Decider::Unknown)
    }

    fn find_decider(&self, instruction: &Instruction) -> Option<Decider> {
        if is_call(instruction) || instruction.op_count() == 0 {
            return None;
        }
        if let Some((size, a, b)) = self.compared(instruction) {
            return Some(Decider::Decimal {
                size,
                a,
                b,
                is_checked: false,
            });
        }
        let size = operand_size(instruction)?;
        let first = self.value(instruction, 0)?;
        let result = |value, is_logic| Decider::Result {
            size,
            value,
            is_logic,
        };
        let second = || self.value(instruction, 1).map(|value| cut(size, value));
        Some(match instruction.mnemonic() {
            Mnemonic::Cmp | Mnemonic::Sub => Decider::Compare(size, first, second()?),
            Mnemonic::Test => result(pair(Operation::And, size, first, second()?), true),
            Mnemonic::And | Mnemonic::Or | Mnemonic::Xor => result(first, true),
            Mnemonic::Add | Mnemonic::Inc | Mnemonic::Dec => result(first, false),
            // The sum stands in memory now.
            Mnemonic::Xadd if instruction.op0_kind() == OpKind::Memory => result(first, false),
            Mnemonic::Cmpxchg => Decider::Compare(size, cut(size, register(RAX)), first),
            Mnemonic::Neg => Decider::Negative(size, first),
            // These only say whether there was any bit to find.
            Mnemonic::Bsf | Mnemonic::Bsr => result(second()?, false),
            // A shift by 0 decides nothing.
            Mnemonic::Shl | Mnemonic::Sal | Mnemonic::Shr | Mnemonic::Sar if matches!(second()?, Value::Number(steps) if steps & 0x1F != 0) => {
                result(first, false)
            }
            Mnemonic::Bt | Mnemonic::Bts | Mnemonic::Btr | Mnemonic::Btc
                if instruction.op0_kind() == OpKind::Register
                    || instruction.op1_kind() != OpKind::Register =>
            {
                Decider::Bit(size, first, second()?)
            }
            _ => return None,
        })
    }

    /// Adds the steps of one instruction. `None` if it is not known.
    fn translate(
        &mut self,
        instruction: &Instruction,
        before: &[Option<Instruction>],
    ) -> Option<()> {
        use Operation as Op;
        let mnemonic = instruction.mnemonic();
        if self.translate_float(instruction).is_some() {
            return Some(());
        }
        // These can read from memory and write into another register.
        let is_rounding = matches!(
            mnemonic,
            Mnemonic::Cvttss2si
                | Mnemonic::Cvttsd2si
                | Mnemonic::Cvtss2si
                | Mnemonic::Cvtsd2si
                | Mnemonic::Vcvttss2si
                | Mnemonic::Vcvttsd2si
                | Mnemonic::Vcvtss2si
                | Mnemonic::Vcvtsd2si
        );
        if is_rounding
            || is_large(instruction.op0_register())
            || is_large(instruction.op1_register())
        {
            let known = self.translate_decimal(instruction);
            if known.is_some() {
                return known;
            }
        }
        match mnemonic {
            Mnemonic::Nop
            | Mnemonic::Endbr64
            | Mnemonic::Endbr32
            | Mnemonic::Cmp
            | Mnemonic::Test
            | Mnemonic::Bt => return Some(()),
            Mnemonic::Cdqe => return self.extend_result(4, 8),
            Mnemonic::Cwde => return self.extend_result(2, 4),
            Mnemonic::Cdq | Mnemonic::Cqo => {
                let size = if mnemonic == Mnemonic::Cdq { 4 } else { 8 };
                let last = Value::Number(u64::from(size) * 8 - 1);
                let value = cut(size, register(RAX));
                self.set(RDX, pair(Op::SignedShiftRight, size, value, last));
                return Some(());
            }
            Mnemonic::Leave => {
                self.set(RSP, self.word(RBP));
                self.pop(RBP);
                return Some(());
            }
            // Ends the program at once. The number says why.
            Mnemonic::Int if instruction.immediate8() == 0x29 => {
                self.add(Action::Do {
                    name: "fast_fail",
                    size: 0,
                    values: vec![cut(4, register(RCX))],
                    result: None,
                });
                return Some(());
            }
            _ if instruction.is_string_instruction() => {
                return match instruction.has_rep_prefix() {
                    true => self.copy_many(instruction),
                    false => self.copy_one(instruction),
                };
            }
            Mnemonic::Xadd | Mnemonic::Cmpxchg | Mnemonic::Xchg
                if instruction.op0_kind() == OpKind::Memory =>
            {
                return self.change_at_once(instruction);
            }
            _ if instruction.has_lock_prefix() => return self.change_at_once(instruction),
            _ if instruction.op_count() == 0 => return None,
            _ => {}
        }

        if mnemonic == Mnemonic::Lea {
            let place = self.place(instruction)?;
            return self.store(instruction, place);
        }
        let size = operand_size(instruction)?;
        let target = self.value(instruction, 0)?;
        if matches!(mnemonic, Mnemonic::Push | Mnemonic::Pop) {
            return self.push_or_pop(instruction, target);
        }
        let set_if = matches!(
            instruction.condition_code(),
            code if code != ConditionCode::None && instruction.op_count() == 1
        );
        if instruction.op_count() == 1 {
            let one = Value::Number(1);
            let value = match mnemonic {
                Mnemonic::Inc => pair(Op::Add, size, target, one),
                Mnemonic::Dec => pair(Op::Subtract, size, target, one),
                Mnemonic::Not => pair(Op::Xor, size, target, Value::Number(mask(size))),
                Mnemonic::Neg => pair(Op::Subtract, size, Value::Number(0), target),
                Mnemonic::Mul | Mnemonic::Imul => {
                    return self.multiply_long(mnemonic, size, target);
                }
                Mnemonic::Div | Mnemonic::Idiv => {
                    return self.divide(mnemonic, size, target, before);
                }
                _ if set_if => self.question(instruction),
                _ => return None,
            };
            return self.store(instruction, value);
        }

        let source = self.value(instruction, 1)?;
        if size == 16 {
            let value = match mnemonic {
                Mnemonic::Movaps
                | Mnemonic::Movups
                | Mnemonic::Movapd
                | Mnemonic::Movupd
                | Mnemonic::Movdqa
                | Mnemonic::Movdqu => source,
                Mnemonic::Xorps | Mnemonic::Xorpd | Mnemonic::Pxor if source == target => {
                    Value::Number(0)
                }
                _ => return None,
            };
            return self.store(instruction, value);
        }
        if instruction.op_count() == 3 {
            let factor = self.value(instruction, 2)?;
            let product = pair(Op::Multiply, size, source, factor);
            return (mnemonic == Mnemonic::Imul).then(|| self.store(instruction, product))?;
        }
        let simple = |operation| pair(operation, size, target.clone(), source.clone());
        // The processor only looks at the lowest bits of the number of steps.
        let shift = |operation| {
            let most = Value::Number(if size == 8 { 0x3F } else { 0x1F });
            let steps = pair(Op::And, 1, cut(1, source.clone()), most);
            pair(operation, size, target.clone(), steps)
        };
        // One bit of a register. In memory it could be far away from the address.
        let bit = |source: &Value| {
            let last = Value::Number(u64::from(size) * 8 - 1);
            let place = pair(Op::And, size, cut(size, source.clone()), last);
            let is_near = instruction.op0_kind() == OpKind::Register
                || instruction.op1_kind() != OpKind::Register;
            is_near.then(|| pair(Op::ShiftLeft, size, Value::Number(1), place))
        };
        let all = Value::Number(mask(size));
        let value = match mnemonic {
            Mnemonic::Bts => pair(Op::Or, size, target.clone(), bit(&source)?),
            Mnemonic::Btc => pair(Op::Xor, size, target.clone(), bit(&source)?),
            Mnemonic::Btr => {
                let others = pair(Op::Xor, size, bit(&source)?, all);
                pair(Op::And, size, target.clone(), others)
            }
            Mnemonic::Mov | Mnemonic::Movzx => source,
            Mnemonic::Movsx | Mnemonic::Movsxd => {
                let from = match instruction.op1_kind() {
                    OpKind::Memory => memory_size(instruction)?,
                    _ => instruction.op1_register().size() as u8,
                };
                extend(from, size, source)
            }
            Mnemonic::Add => simple(Op::Add),
            Mnemonic::Sub => simple(Op::Subtract),
            Mnemonic::And => simple(Op::And),
            Mnemonic::Or => simple(Op::Or),
            Mnemonic::Xor => simple(Op::Xor),
            Mnemonic::Imul => simple(Op::Multiply),
            Mnemonic::Adc => pair(Op::Add, size, simple(Op::Add), self.question(instruction)),
            Mnemonic::Sbb => pair(
                Op::Subtract,
                size,
                simple(Op::Subtract),
                self.question(instruction),
            ),
            Mnemonic::Shl | Mnemonic::Sal => shift(Op::ShiftLeft),
            Mnemonic::Shr => shift(Op::ShiftRight),
            Mnemonic::Sar => shift(Op::SignedShiftRight),
            Mnemonic::Rol => shift(Op::RotateLeft),
            Mnemonic::Ror => shift(Op::RotateRight),
            _ if instruction.condition_code() != ConditionCode::None => {
                choose(self.question(instruction), source, target)
            }
            _ => return None,
        };
        self.store(instruction, value)
    }

    fn extend_result(&mut self, from: u8, to: u8) -> Option<()> {
        self.set(RAX, extend(from, to, register(RAX)));
        Some(())
    }

    /// Copies or writes one value, and goes on to the next place. Windows takes care that these
    /// always go forwards.
    fn copy_one(&mut self, instruction: &Instruction) -> Option<()> {
        if instruction.has_rep_prefix() || instruction.has_repne_prefix() {
            return None;
        }
        let size = memory_size(instruction)?;
        let value = match instruction.mnemonic() {
            Mnemonic::Movsb | Mnemonic::Movsw | Mnemonic::Movsd | Mnemonic::Movsq => {
                read(size, self.word(RSI))
            }
            Mnemonic::Stosb | Mnemonic::Stosw | Mnemonic::Stosd | Mnemonic::Stosq => {
                cut(size, register(RAX))
            }
            _ => return None,
        };
        let moves_source = matches!(value, Value::Read { .. });
        self.add(Action::Write {
            size,
            place: self.word(RDI),
            value,
        });
        let by = Value::Number(size.into());
        if moves_source {
            self.set(RSI, self.sum(self.word(RSI), by.clone()));
        }
        self.set(RDI, self.sum(self.word(RDI), by));
        Some(())
    }

    /// The same for as many values as `rcx` says.
    fn copy_many(&mut self, instruction: &Instruction) -> Option<()> {
        let size = memory_size(instruction)?;
        let (to, from, count) = (self.word(RDI), self.word(RSI), self.word(RCX));
        let (name, values) = match instruction.mnemonic() {
            Mnemonic::Movsb | Mnemonic::Movsw | Mnemonic::Movsd | Mnemonic::Movsq => {
                ("copy", vec![from, to, count])
            }
            Mnemonic::Stosb | Mnemonic::Stosw | Mnemonic::Stosd | Mnemonic::Stosq => {
                ("fill", vec![to, cut(size, register(RAX)), count])
            }
            _ => return None,
        };
        self.add(Action::Do {
            name,
            size,
            values,
            result: None,
        });
        let all = Value::Number(size.into());
        let all = pair(Operation::Multiply, self.word, self.word(RCX), all);
        if name == "copy" {
            self.set(RSI, self.sum(self.word(RSI), all.clone()));
        }
        self.set(RDI, self.sum(self.word(RDI), all));
        self.set(RCX, Value::Number(0));
        Some(())
    }

    /// Reads and changes a value in memory so that no other thread can come between.
    fn change_at_once(&mut self, instruction: &Instruction) -> Option<()> {
        if instruction.op0_kind() != OpKind::Memory {
            return None;
        }
        let size = memory_size(instruction)?;
        let place = self.place(instruction)?;
        let mut values = vec![place];
        if instruction.op_count() == 2 {
            values.push(cut(size, self.value(instruction, 1)?));
        }
        let mut result = None;
        // A number in a register can lead to a bit far away from the address.
        let is_fixed = instruction.op_count() == 2 && instruction.op1_kind() != OpKind::Register;
        let name = match instruction.mnemonic() {
            Mnemonic::Add => "atomic_add",
            Mnemonic::Sub => "atomic_subtract",
            Mnemonic::And => "atomic_and",
            Mnemonic::Or => "atomic_or",
            Mnemonic::Xor => "atomic_xor",
            Mnemonic::Bts if is_fixed => "atomic_set_bit",
            Mnemonic::Btr if is_fixed => "atomic_clear_bit",
            Mnemonic::Btc if is_fixed => "atomic_flip_bit",
            Mnemonic::Inc | Mnemonic::Dec => {
                values.push(Value::Number(1));
                match instruction.mnemonic() {
                    Mnemonic::Inc => "atomic_add",
                    _ => "atomic_subtract",
                }
            }
            // These give back what was there before.
            Mnemonic::Xadd | Mnemonic::Xchg => {
                result = Some(place_of(instruction.op1_register())?.0);
                match instruction.mnemonic() {
                    Mnemonic::Xadd => "atomic_add",
                    _ => "atomic_exchange",
                }
            }
            Mnemonic::Cmpxchg => {
                values.insert(1, cut(size, register(RAX)));
                result = Some(RAX);
                "atomic_compare_exchange"
            }
            _ => return None,
        };
        // A shorter answer would leave the rest of the register as it is.
        if result.is_some() && size < 4 {
            return None;
        }
        self.add(Action::Do {
            name,
            size,
            values,
            result,
        });
        Some(())
    }

    fn push_or_pop(&mut self, instruction: &Instruction, target: Value) -> Option<()> {
        let size = match instruction.op0_kind() {
            OpKind::Register => instruction.op0_register().size() as u8,
            OpKind::Memory => memory_size(instruction)?,
            _ => self.word,
        };
        if size != self.word {
            return None;
        }
        if instruction.mnemonic() == Mnemonic::Pop {
            let (place, _) = place_of(instruction.op0_register())?;
            let is_simple = instruction.op0_kind() == OpKind::Register && place < XMM0;
            return (is_simple && place != RSP).then(|| self.pop(place));
        }
        if self.word == 4 {
            self.add(Action::Push(target));
        } else {
            let place = self.sum(self.word(RSP), Value::Number(8_u64.wrapping_neg()));
            self.add(Action::Write {
                size,
                place,
                value: target,
            });
            self.move_stack(-8);
        }
        Some(())
    }

    fn pop(&mut self, place: u8) {
        if self.word == 4 {
            self.add(Action::Pop(place));
        } else {
            self.set(place, read(8, self.word(RSP)));
            self.move_stack(8);
        }
    }

    /// A product that is twice as long. Its upper half goes to `rdx`.
    fn multiply_long(&mut self, mnemonic: Mnemonic, size: u8, by: Value) -> Option<()> {
        if size < 4 || by.mentions(Variable::Register(RDX)) {
            return None;
        }
        let high = match mnemonic {
            Mnemonic::Mul => Operation::MultiplyHigh,
            _ => Operation::SignedMultiplyHigh,
        };
        let value = cut(size, register(RAX));
        self.set(RDX, pair(high, size, value.clone(), by.clone()));
        self.set(RAX, pair(Operation::Multiply, size, value, by));
        Some(())
    }

    /// The upper half of what is divided stands in `rdx`. Nearly always it is only the sign.
    fn divide(
        &mut self,
        mnemonic: Mnemonic,
        size: u8,
        by: Value,
        before: &[Option<Instruction>],
    ) -> Option<()> {
        let is_signed = mnemonic == Mnemonic::Idiv;
        let expected = match (is_signed, size) {
            (true, 4) => Mnemonic::Cdq,
            (true, 8) => Mnemonic::Cqo,
            (false, 4 | 8) => Mnemonic::Xor,
            _ => return None,
        };
        let changed = 1 << RDX | if is_signed { 1 << RAX } else { 0 };
        let mut is_known = false;
        for instruction in before.iter().rev().take(MOST_STEPS_BACK) {
            let instruction = instruction.as_ref()?;
            let is_zero = instruction.op0_register() == instruction.op1_register()
                && instruction.op0_register() == Register::EDX;
            if instruction.mnemonic() == expected && (is_signed || is_zero) {
                is_known = true;
                break;
            }
            if is_call(instruction) || self.used(instruction).1 & changed != 0 {
                return None;
            }
        }
        if !is_known || by.mentions(Variable::Register(RDX)) {
            return None;
        }
        let (divide, rest) = if is_signed {
            (Operation::SignedDivide, Operation::SignedRemainder)
        } else {
            (Operation::Divide, Operation::Remainder)
        };
        let value = cut(size, register(RAX));
        self.set(RDX, pair(rest, size, value.clone(), by.clone()));
        self.set(RAX, pair(divide, size, value, by));
        Some(())
    }
}

/// How a question about the flags is written if it has no simple meaning.
fn flags_text(code: ConditionCode) -> String {
    format!("flags({:?})", format!("{code:?}"))
}

pub fn memory_size(instruction: &Instruction) -> Option<u8> {
    let size = instruction.memory_size().size();
    matches!(size, 1 | 2 | 4 | 8 | 16).then_some(size as u8)
}

/// The size of the first operand.
fn operand_size(instruction: &Instruction) -> Option<u8> {
    match instruction.op0_kind() {
        OpKind::Register => Some(instruction.op0_register().size() as u8),
        OpKind::Memory => memory_size(instruction),
        _ => Some(8),
    }
}

/// The number of a register, and where in it this part starts, in bits.
pub fn place_of(name: Register) -> Option<(u8, u8)> {
    match name {
        Register::FS => Some((FS, 0)),
        Register::GS => Some((GS, 0)),
        Register::AH | Register::CH | Register::DH | Register::BH => {
            Some((name.full_register().number() as u8, 8))
        }
        _ if name.is_gpr() => Some((name.full_register().number() as u8, 0)),
        _ if name.is_mm() => Some((MM0 + name.number() as u8, 0)),
        _ if name.is_vector_register() && name.number() < 16 => {
            Some((XMM0 + name.number() as u8, 0))
        }
        _ => None,
    }
}

/// How functions call each other in this program.
pub fn rules_for(program: &Program) -> &'static Rules {
    if program.has_arm_code() {
        return &Rules::ARM;
    }
    match (program.header.kind, program.header.format) {
        (Kind::Bits32, _) => &Rules::BITS_32,
        (Kind::Bits64, Format::Windows) => &Rules::WINDOWS,
        (Kind::Bits64, Format::Linux) => &Rules::LINUX,
    }
}

/// Whether arguments are given in registers.
pub fn has_register_arguments(program: &Program) -> bool {
    program.header.kind == Kind::Bits64
}
