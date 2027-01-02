//! Translates the older instructions for decimal numbers, such as `fld` and `fmul`. Most 32-bit
//! programs use them.
//!
//! They keep up to eight numbers in a pile: `fld` puts one on top, `fstp` takes one away. The same
//! place in the pile has another name after each of them. Here it is found out how high the pile is
//! at each instruction, so that every number keeps one name: `float_1` lies at the bottom.
//!
//! The processor calculates with a few more digits than an `f64` has.

use std::collections::{HashMap, HashSet};

use iced_x86::{ConditionCode, CpuidFeature, FlowControl, Instruction, Mnemonic, OpKind, Register};

use super::{Action, Lifter, is_call};
use crate::analysis::Program;
use crate::analysis::code::listing::{Listing, instruction_at};
use crate::analysis::pseudocode::calls::stack::behind_jumps;
use crate::analysis::pseudocode::value::*;

/// So many numbers fit into the pile.
const HIGHEST: u8 = 8;
/// So often it is tried to find the calls that give back a number.
const MOST_ROUNDS: usize = 12;
/// So many numbers a function can find in the pile at its start.
const MOST_GIVEN: u8 = 4;
/// Functions of the compiler that take numbers from the pile are short.
const LONGEST_HELPER: u32 = 400;
/// So far behind a comparison its answer is looked for.
const MOST_STEPS_AHEAD: usize = 10;

/// How high the pile is before each instruction, and what the calls do with it.
#[derive(Debug, Default)]
pub struct Floats {
    heights: Vec<u8>,
    calls: HashMap<usize, Effect>,
}

/// What a call takes from the pile, and whether it puts its result there.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Effect {
    pub takes: u8,
    pub gives: bool,
    /// Turns the number that it takes into a whole one. C programs do this with `(int)x`.
    pub is_whole: bool,
}

/// The height at a place, and the last call on each way there.
#[derive(Debug, Clone, Default)]
struct State {
    height: u8,
    calls: Vec<usize>,
    /// Nothing but the start of the function lies before it.
    is_start: bool,
}

impl Floats {
    /// Nothing if the function does not use the pile, or if its height is not certain.
    pub fn height(&self, place: usize) -> Option<u8> {
        self.heights.get(place).copied()
    }

    pub fn effect(&self, place: usize) -> Effect {
        self.calls.get(&place).copied().unwrap_or_default()
    }
}

fn is_float(instruction: &Instruction) -> bool {
    let features = instruction.cpuid_features().iter();
    let mut features = features.copied();
    features.any(|feature| {
        matches!(
            feature,
            CpuidFeature::FPU | CpuidFeature::FPU287 | CpuidFeature::FPU387
        )
    })
}

/// How high the pile must be at least for an instruction.
fn needs(instruction: &Instruction) -> u8 {
    use Mnemonic as M;
    let operands = (0..instruction.op_count()).filter(|&operand| {
        instruction.op_kind(operand) == OpKind::Register && instruction.op_register(operand).is_st()
    });
    let deepest = operands.map(|operand| instruction.op_register(operand).number() as u8 + 1);
    let deepest = deepest.max().unwrap_or(0);
    match instruction.mnemonic() {
        // This place is only written.
        M::Fst | M::Fstp => 1,
        M::Fld => deepest,
        M::Fild | M::Fbld | M::Fld1 | M::Fldz | M::Fldpi => 0,
        M::Fldl2e | M::Fldl2t | M::Fldln2 | M::Fldlg2 => 0,
        M::Fcompp | M::Fucompp | M::Fpatan | M::Fyl2x | M::Fyl2xp1 => 2,
        M::Fprem | M::Fprem1 | M::Fscale => 2,
        M::Fldcw | M::Fnstcw | M::Fstcw | M::Fnclex | M::Fclex | M::Fnstsw | M::Fstsw => 0,
        M::Fninit | M::Finit | M::Wait | M::Fnop | M::Fnstenv | M::Fstenv => 0,
        _ => deepest.max(1),
    }
}

/// The height after an instruction that is no call.
fn after(instruction: &Instruction, height: u8) -> Option<u8> {
    use Mnemonic as M;
    match instruction.mnemonic() {
        M::Fninit | M::Finit => return Some(0),
        // These move the pile itself, or load another one.
        M::Ffree | M::Ffreep | M::Fincstp | M::Fdecstp => return None,
        M::Fldenv | M::Frstor | M::Fnsave | M::Fsave | M::Fxrstor => return None,
        _ => {}
    }
    let change = instruction.fpu_stack_increment_info();
    // The processor counts from the other side: taking one away is `+1`.
    let height = i32::from(height) - change.increment();
    u8::try_from(height)
        .ok()
        .filter(|&height| height <= HIGHEST)
}

/// What the name of a helper of the compiler says: what it takes and gives.
fn known_effect(name: &str) -> Option<Effect> {
    let name = name.rsplit('!').next()?.trim_start_matches('_');
    if name.starts_with("ftol") || name.starts_with("ftoui") || name.starts_with("ftoul") {
        return Some(Effect {
            takes: 1,
            gives: false,
            is_whole: true,
        });
    }
    let (_, takes) = calculation(name)?;
    Some(Effect {
        takes,
        gives: true,
        is_whole: false,
    })
}

/// The functions of C that get their numbers in the pile: what they are called, and how many.
fn calculation(name: &str) -> Option<(&str, u8)> {
    let name = name.rsplit('!').next()?.trim_start_matches('_');
    let name = name.strip_prefix("CI")?;
    Some(match name {
        "pow" | "atan2" | "fmod" => (name, 2),
        "acos" | "asin" | "atan" | "cos" | "cosh" | "exp" | "log" | "log10" | "sin" | "sinh"
        | "sqrt" | "tan" | "tanh" => (name, 1),
        _ => return None,
    })
}

/// What a short function does with the pile, on one way through it. All ways do the same.
fn effect_of(program: &Program, address: u32) -> Effect {
    let nothing = Effect::default();
    let mut address = behind_jumps(program, address);
    let Some(function) = program.code.function_at(address) else {
        return nothing;
    };
    if function.start != address || function.end - address > LONGEST_HELPER {
        return nothing;
    }
    let (mut height, mut lowest) = (0_i32, 0_i32);
    let mut is_long_whole = false;
    for _ in 0..LONGEST_HELPER {
        let Some(instruction) = instruction_at(program, address) else {
            return nothing;
        };
        if is_float(&instruction) {
            lowest = lowest.min(height - i32::from(needs(&instruction)));
            height -= instruction.fpu_stack_increment_info().increment();
            is_long_whole |= matches!(instruction.mnemonic(), Mnemonic::Fistp | Mnemonic::Fisttp)
                && instruction.memory_size().size() == 8;
        }
        address = match instruction.flow_control() {
            FlowControl::Next | FlowControl::ConditionalBranch => {
                address + instruction.len() as u32
            }
            FlowControl::UnconditionalBranch => match program.code.jumps_from(address).next() {
                Some(next) if (function.start..function.end).contains(&next) => next,
                _ => return nothing,
            },
            FlowControl::Return => break,
            _ => return nothing,
        };
    }
    let gives = height - lowest;
    match u8::try_from(-lowest) {
        Ok(takes @ 1..=2) if (0..=1).contains(&gives) => Effect {
            takes,
            gives: gives == 1,
            is_whole: takes == 1 && gives == 0 && is_long_whole,
        },
        _ => nothing,
    }
}

/// An `f64` that an instruction puts on the pile.
fn built_in(mnemonic: Mnemonic) -> Option<f64> {
    use std::f64::consts;
    Some(match mnemonic {
        Mnemonic::Fld1 => 1.0,
        Mnemonic::Fldz => 0.0,
        Mnemonic::Fldpi => consts::PI,
        Mnemonic::Fldl2e => consts::LOG2_E,
        Mnemonic::Fldl2t => consts::LOG2_10,
        Mnemonic::Fldln2 => consts::LN_2,
        Mnemonic::Fldlg2 => consts::LOG10_2,
        _ => return None,
    })
}

fn decimal(number: f64) -> Value {
    Value::Decimal {
        size: 8,
        bits: number.to_bits(),
    }
}

/// What `a` is compared with, and whether the two numbers stand in the pile.
fn is_comparison(mnemonic: Mnemonic) -> bool {
    use Mnemonic as M;
    matches!(
        mnemonic,
        M::Fcom | M::Fcomp | M::Fcompp | M::Fucom | M::Fucomp | M::Fucompp | M::Ftst
    ) || matches!(mnemonic, M::Ficom | M::Ficomp)
}

/// The answer that `test ah, number` finds after a comparison of `a` and `b`. The bits are 1 for
/// less, 4 for no number, and 0x40 for equal; all three if one side is no number.
fn answer(number: u64, code: ConditionCode, a: &Value, b: &Value) -> Option<Value> {
    use ConditionCode as Code;
    use Operation as Op;
    let ask = |operation| pair(operation, 8, a.clone(), b.clone());
    let is_known = number & !0x45 == 0;
    let some = || match number & 0x45 {
        0x01 | 0x05 => Some(opposite(ask(Op::DecimalGreaterEqual))),
        0x40 | 0x44 => {
            let differs = pair(Op::Or, 1, ask(Op::DecimalLess), ask(Op::DecimalGreater));
            Some(opposite(differs))
        }
        0x41 | 0x45 => Some(opposite(ask(Op::DecimalGreater))),
        0x04 => Some(ask(Op::DecimalNone)),
        _ => None,
    };
    // An odd number of the bits is set.
    let odd = || match number & 0x45 {
        0x05 => Some(ask(Op::DecimalLess)),
        0x44 => Some(ask(Op::DecimalEqual)),
        0x41 => Some(pair(Op::DecimalGreaterEqual, 8, b.clone(), a.clone())),
        _ => some(),
    };
    match code {
        _ if !is_known => None,
        Code::ne => some(),
        Code::e => some().map(opposite),
        Code::np => odd(),
        Code::p => odd().map(opposite),
        _ => None,
    }
}

impl Lifter<'_> {
    /// Follows the height of the pile on all ways through a function. O(n) steps for n
    /// instructions, a few times if calls give back numbers.
    pub fn find_floats(&self, listing: &Listing, all: &[Option<Instruction>]) -> Floats {
        if !all.iter().flatten().any(is_float) {
            return Floats::default();
        }
        let mut helpers = HashMap::new();
        let mut giving = HashSet::new();
        // Some helpers of the compiler get their numbers in the pile.
        let mut given = 0;
        for _ in 0..MOST_ROUNDS {
            let before = (giving.len(), given);
            let floats = self.follow_floats(listing, all, &mut giving, &mut given, &mut helpers);
            let Some(floats) = floats else {
                if before != (giving.len(), given) {
                    continue;
                }
                break;
            };
            if before == (giving.len(), given) {
                return floats;
            }
        }
        Floats::default()
    }

    /// `giving`: the calls that give back a number. New ones are added. `given`: how many numbers
    /// are there at the start.
    fn follow_floats(
        &self,
        listing: &Listing,
        all: &[Option<Instruction>],
        giving: &mut HashSet<usize>,
        given: &mut u8,
        helpers: &mut HashMap<u32, Effect>,
    ) -> Option<Floats> {
        let mut floats = Floats {
            heights: vec![0; all.len()],
            calls: HashMap::new(),
        };
        let mut at_start: Vec<Option<State>> = vec![None; listing.blocks.len()];
        for first in 0..listing.blocks.len() {
            // Nothing leads to some blocks, such as the one that handles an error.
            if at_start[first].is_some() {
                continue;
            }
            at_start[first] = Some(State {
                height: if first == 0 { *given } else { 0 },
                calls: Vec::new(),
                is_start: first == 0,
            });
            let mut open = vec![first];
            while let Some(number) = open.pop() {
                let block = &listing.blocks[number];
                let mut state = at_start[number].clone()?;
                for place in block.first..block.end {
                    floats.heights[place] = state.height;
                    let Some(instruction) = &all[place] else {
                        continue;
                    };
                    if is_call(instruction) {
                        let height = state.height;
                        let mut effect = self.effect_at(instruction, height, helpers);
                        effect.gives |= giving.contains(&place);
                        state.height = height - effect.takes + u8::from(effect.gives);
                        state.calls = vec![place];
                        state.is_start = false;
                        if effect != Effect::default() {
                            floats.calls.insert(place, effect);
                        }
                    } else if is_float(instruction) {
                        // A number that is missing comes from the last call.
                        if needs(instruction) > state.height {
                            if state.is_start && *given < MOST_GIVEN {
                                *given += 1;
                                return None;
                            }
                            give(&state.calls, giving)?;
                            state.height += 1;
                            if needs(instruction) > state.height {
                                return None;
                            }
                        }
                        state.height = after(instruction, state.height)?;
                    }
                    if state.height > HIGHEST {
                        return None;
                    }
                }
                for way in &block.ways {
                    match &mut at_start[way.to] {
                        Some(there) if there.height == state.height => {
                            there.is_start &= state.is_start;
                            // At most a few calls are the last one before a place.
                            for &call in &state.calls {
                                if !there.calls.contains(&call) && there.calls.len() < 4 {
                                    there.calls.push(call);
                                }
                            }
                        }
                        Some(there) => {
                            let (low, high) = match there.height < state.height {
                                true => (&*there, &state),
                                false => (&state, &*there),
                            };
                            if high.height - low.height == 1 {
                                give(&low.calls, giving);
                            }
                            return None;
                        }
                        nothing => {
                            *nothing = Some(state.clone());
                            open.push(way.to);
                        }
                    }
                }
            }
        }
        Some(floats)
    }

    fn effect_at(
        &self,
        call: &Instruction,
        height: u8,
        helpers: &mut HashMap<u32, Effect>,
    ) -> Effect {
        // Nobody leaves numbers in the pile during a call, unless they are meant for it.
        let target = self.near_targets(call).filter(|_| height > 0);
        let Some((address, _)) = target else {
            return Effect::default();
        };
        let program = self.program;
        let effect = *helpers.entry(address).or_insert_with(|| {
            let name = program.name_of(behind_jumps(program, address));
            let known = name.and_then(|name| known_effect(&name));
            known.unwrap_or_else(|| effect_of(program, address))
        });
        match effect.takes <= height {
            true => effect,
            false => Effect::default(),
        }
    }

    /// The name of a place in the pile, counted from its top.
    fn float_place(&self, from_top: u8) -> Option<u8> {
        let height = self.height?;
        Some(FLOAT + height.checked_sub(from_top + 1)?)
    }

    fn float(&self, from_top: u8) -> Option<Value> {
        self.float_place(from_top).map(register)
    }

    /// Puts a number on top of the pile.
    fn push_float(&mut self, value: Value) -> Option<()> {
        let height = self.height.filter(|&height| height < HIGHEST)?;
        self.set(FLOAT + height, value);
        Some(())
    }

    /// The `f64` in an operand.
    fn float_in(&self, instruction: &Instruction, operand: u32) -> Option<Value> {
        if instruction.op_kind(operand) == OpKind::Register {
            let name = instruction.op_register(operand);
            return name.is_st().then(|| self.float(name.number() as u8))?;
        }
        match instruction.memory_size().size() {
            8 => self.decimal(instruction, operand, 8),
            4 => Some(longer(self.decimal(instruction, operand, 4)?)),
            _ => None,
        }
    }

    fn whole_in(&self, instruction: &Instruction) -> Option<Value> {
        let size = instruction.memory_size().size() as u8;
        let value = self.value(instruction, 0)?;
        matches!(size, 2 | 4 | 8).then(|| convert(Conversion::FromWhole, size, 8, value))
    }

    /// Adds the steps of an instruction that uses the pile. `None` if it is none, or not known.
    pub fn translate_float(&mut self, instruction: &Instruction) -> Option<()> {
        use Mnemonic as M;
        use Operation as Op;
        self.height?;
        if !is_float(instruction) {
            return None;
        }
        let mnemonic = instruction.mnemonic();
        if let Some(number) = built_in(mnemonic) {
            return self.push_float(decimal(number));
        }
        let size = instruction.memory_size().size();
        let is_memory = instruction.op_count() > 0 && instruction.op0_kind() == OpKind::Memory;
        match mnemonic {
            M::Wait | M::Fnop => {}
            M::Fld if is_memory && size == 10 => {
                let place = self.place(instruction)?;
                let to = FLOAT + self.height.filter(|&height| height < HIGHEST)?;
                self.say(Some(to), 8, "read::<f80>({0})", vec![place]);
            }
            M::Fld => {
                let value = self.float_in(instruction, 0)?;
                return self.push_float(value);
            }
            M::Fild => {
                let value = self.whole_in(instruction)?;
                return self.push_float(value);
            }
            M::Fst | M::Fstp if is_memory && size == 10 => {
                let values = vec![self.place(instruction)?, self.float(0)?];
                self.change("write::<f80>({0}, {f1})", values);
            }
            M::Fst | M::Fstp => {
                let value = self.float(0)?;
                if is_memory {
                    let value = match size {
                        4 => convert(Conversion::Length, 8, 4, value),
                        _ => value,
                    };
                    return self.store(instruction, value);
                }
                let to = self.float_place(instruction.op0_register().number() as u8)?;
                if register(to) != value {
                    self.set(to, value);
                }
            }
            M::Fist | M::Fistp | M::Fisttp => {
                let how = match mnemonic {
                    M::Fisttp => Conversion::ToWhole,
                    _ => Conversion::ToNearest,
                };
                let value = convert(how, 8, size as u8, self.float(0)?);
                return self.store(instruction, value);
            }
            M::Fxch => {
                let other = instruction.op1_register().number() as u8;
                let (top, other) = (self.float_place(0)?, self.float_place(other)?);
                if top != other {
                    self.set(SPARE, register(top));
                    self.set(top, register(other));
                    self.set(other, register(SPARE));
                }
            }
            M::Fadd | M::Faddp | M::Fiadd => {
                return self.calculate_float(instruction, Op::DecimalAdd, false);
            }
            M::Fmul | M::Fmulp | M::Fimul => {
                return self.calculate_float(instruction, Op::DecimalMultiply, false);
            }
            M::Fsub | M::Fsubp | M::Fisub => {
                return self.calculate_float(instruction, Op::DecimalSubtract, false);
            }
            M::Fsubr | M::Fsubrp | M::Fisubr => {
                return self.calculate_float(instruction, Op::DecimalSubtract, true);
            }
            M::Fdiv | M::Fdivp | M::Fidiv => {
                return self.calculate_float(instruction, Op::DecimalDivide, false);
            }
            M::Fdivr | M::Fdivrp | M::Fidivr => {
                return self.calculate_float(instruction, Op::DecimalDivide, true);
            }
            M::Fchs | M::Fabs | M::Fsqrt => {
                let (top, value) = (self.float_place(0)?, self.float(0)?);
                let sign = 1_u64 << 63;
                let value = match mnemonic {
                    M::Fchs => pair(Op::Xor, 8, value, Value::Number(sign)),
                    M::Fabs => pair(Op::And, 8, value, Value::Number(!sign)),
                    _ => convert(Conversion::Root, 8, 8, value),
                };
                self.set(top, value);
            }
            M::Fsin | M::Fcos | M::Frndint | M::F2xm1 => {
                let text = match mnemonic {
                    M::Fsin => "cpu::sin({f0})",
                    M::Fcos => "cpu::cos({f0})",
                    M::Frndint => "cpu::round({f0})",
                    _ => "cpu::exp2_minus_1({f0})",
                };
                let (top, value) = (self.float_place(0)?, self.float(0)?);
                self.say(Some(top), 8, text, vec![value]);
            }
            M::Fprem | M::Fprem1 | M::Fscale => {
                let text = match mnemonic {
                    M::Fprem => "cpu::remainder({f0}, {f1})",
                    M::Fprem1 => "cpu::nearest_remainder({f0}, {f1})",
                    _ => "cpu::times_power_of_2({f0}, {f1})",
                };
                let top = self.float_place(0)?;
                let values = vec![self.float(0)?, self.float(1)?];
                self.say(Some(top), 8, text, values);
                // Says whether the processor has to do it again.
                if mnemonic != M::Fscale {
                    self.say(
                        Some(FLOAT_FLAGS),
                        2,
                        "cpu::remainder_flags({f0})",
                        vec![register(top)],
                    );
                }
            }
            M::Fpatan | M::Fyl2x | M::Fyl2xp1 => {
                let text = match mnemonic {
                    M::Fpatan => "cpu::atan2({f1}, {f0})",
                    M::Fyl2x => "{f1} * cpu::log2({f0})",
                    _ => "{f1} * cpu::log2_of_1_plus({f0})",
                };
                let to = self.float_place(1)?;
                let values = vec![self.float(0)?, self.float(1)?];
                self.say(Some(to), 8, text, values);
            }
            M::Fsincos | M::Fptan => {
                let (top, value) = (self.float_place(0)?, self.float(0)?);
                if mnemonic == M::Fptan {
                    self.say(Some(top), 8, "cpu::tan({f0})", vec![value]);
                    return self.push_float(decimal(1.0));
                }
                let new = FLOAT + self.height.filter(|&height| height < HIGHEST)?;
                self.say(Some(new), 8, "cpu::cos({f0})", vec![value.clone()]);
                self.say(Some(top), 8, "cpu::sin({f0})", vec![value]);
            }
            _ if is_comparison(mnemonic) => {
                let (a, b) = self.floats_compared(instruction)?;
                self.say(Some(FLOAT_FLAGS), 2, "cpu::compare({f0}, {f1})", vec![a, b]);
            }
            M::Fxam => {
                let value = self.float(0)?;
                self.say(Some(FLOAT_FLAGS), 2, "cpu::classify({f0})", vec![value]);
            }
            // Their answer stands in the flags of the processor.
            M::Fcomi | M::Fcomip | M::Fucomi | M::Fucomip => {}
            M::Fnstsw | M::Fstsw => {
                return self.store(instruction, cut(2, register(FLOAT_FLAGS)));
            }
            _ if instruction.condition_code() != ConditionCode::None => {
                let (top, old) = (self.float_place(0)?, self.float(0)?);
                let new = self.float_in(instruction, 1)?;
                let value = choose(self.question(instruction), new, old);
                self.set(top, value);
            }
            _ => return None,
        }
        Some(())
    }

    /// The first operand is also the result. Without one, it is the top of the pile.
    fn calculate_float(
        &mut self,
        instruction: &Instruction,
        operation: Operation,
        is_turned: bool,
    ) -> Option<()> {
        let is_memory = instruction.op0_kind() == OpKind::Memory;
        let (to, b) = match is_memory {
            true if is_whole(instruction.mnemonic()) => {
                (self.float_place(0)?, self.whole_in(instruction)?)
            }
            true => (self.float_place(0)?, self.float_in(instruction, 0)?),
            false => {
                let to = instruction.op0_register().number() as u8;
                (self.float_place(to)?, self.float_in(instruction, 1)?)
            }
        };
        let a = register(to);
        let value = match is_turned {
            true => pair(operation, 8, b, a),
            false => pair(operation, 8, a, b),
        };
        self.set(to, value);
        Some(())
    }

    /// The two numbers that an instruction compares.
    pub fn floats_compared(&self, instruction: &Instruction) -> Option<(Value, Value)> {
        use Mnemonic as M;
        let first = self.float(0)?;
        let second = match instruction.mnemonic() {
            M::Ftst => decimal(0.0),
            M::Fcompp | M::Fucompp => self.float(1)?,
            M::Ficom | M::Ficomp => self.whole_in(instruction)?,
            _ => self.float_in(instruction, instruction.op_count().checked_sub(1)?)?,
        };
        Some((first, second))
    }

    /// Older processors take the answer of a comparison on a detour: `fnstsw ax`, and then
    /// `test ah, 5` or `sahf`. This finds the instructions behind a comparison that do this, and
    /// answers what is asked about them. Returns their places.
    pub fn answer_floats(
        &mut self,
        place: usize,
        rest: &[Option<Instruction>],
        questions: &HashMap<usize, Vec<(u32, ConditionCode)>>,
    ) -> Vec<usize> {
        let Some(Some(instruction)) = rest.first() else {
            return Vec::new();
        };
        if !is_comparison(instruction.mnemonic()) {
            return Vec::new();
        }
        let Some((a, b)) = self.floats_compared(instruction) else {
            return Vec::new();
        };
        let mut answered = Vec::new();
        let mut is_taken = false;
        let near = rest.iter().enumerate().skip(1).take(MOST_STEPS_AHEAD);
        for (distance, instruction) in near {
            let Some(instruction) = instruction else {
                break;
            };
            let mnemonic = instruction.mnemonic();
            let first = match instruction.op0_kind() {
                OpKind::Register if instruction.op_count() > 0 => instruction.op0_register(),
                _ => Register::None,
            };
            if matches!(mnemonic, Mnemonic::Fnstsw | Mnemonic::Fstsw) {
                is_taken = first == Register::AX;
                continue;
            }
            if is_comparison(mnemonic) || is_call(instruction) {
                break;
            }
            let is_test = mnemonic == Mnemonic::Test
                && first == Register::AH
                && instruction.op1_kind() == OpKind::Immediate8;
            if is_taken && (is_test || mnemonic == Mnemonic::Sahf) {
                let asked = questions.get(&(place + distance));
                let asked = asked.map_or(&[][..], Vec::as_slice);
                let answers: Option<Vec<_>> = asked
                    .iter()
                    .map(|&(asker, code)| {
                        let found = match is_test {
                            true => answer(instruction.immediate(1), code, &a, &b),
                            false => self.ask_decimal(&a, &b, asker, code, asked),
                        };
                        found.map(|answer| (asker, answer))
                    })
                    .collect();
                if let Some(answers) = answers {
                    for (asker, answer) in answers {
                        self.add(Action::Set(Variable::Flag(asker), answer));
                    }
                    answered.push(place + distance);
                }
                continue;
            }
            if self.used(instruction).1 >> RAX & 1 == 1 {
                break;
            }
        }
        answered
    }

    /// What a call does with the pile, apart from what it does as a function. `true` if nothing
    /// else has to be written for it.
    pub fn take_floats(&mut self, instruction: &Instruction, effect: Effect) -> bool {
        let Some(height) = self.height.filter(|_| effect.takes > 0) else {
            return false;
        };
        let program = self.program;
        let target = self.near_targets(instruction);
        let name = target.and_then(|(address, _)| program.name_of(behind_jumps(program, address)));
        let name = name.unwrap_or_default();
        let (Some(top), Some(lowest)) = (self.float(0), height.checked_sub(effect.takes)) else {
            return false;
        };
        if let Some((name, takes)) = calculation(&name) {
            let (text, values) = match (takes, self.float(1)) {
                (2, Some(other)) => (format!("{name}({{f0}}, {{f1}})"), vec![other, top]),
                _ => (format!("{name}({{f0}})"), vec![top]),
            };
            self.say(Some(FLOAT + lowest), 8, text, values);
            return true;
        }
        if effect.is_whole {
            // The result stands in two registers: `edx` has the upper half.
            let whole = convert(Conversion::ToWhole, 8, 8, top);
            let upper = pair(Operation::ShiftRight, 8, whole.clone(), Value::Number(32));
            self.set(RDX, cut(4, upper));
            self.set(RAX, cut(4, whole));
            return true;
        }
        for place in lowest..height {
            self.change("float_argument({f0})", vec![register(FLOAT + place)]);
        }
        false
    }

    /// Takes the number that a call gives back.
    pub fn give_float(&mut self, effect: Effect) {
        if let Some(height) = self.height.filter(|_| effect.gives) {
            let to = FLOAT + height - effect.takes;
            self.say(Some(to), 8, FLOAT_RESULT, Vec::new());
        }
    }
}

/// Stands behind a call that gives back a decimal number.
pub const FLOAT_RESULT: &str = "float_result()";

/// Notes that calls give back a number. Nothing if all of them do already.
fn give(calls: &[usize], giving: &mut HashSet<usize>) -> Option<()> {
    let count = giving.len();
    giving.extend(calls);
    (giving.len() > count).then_some(())
}

fn is_whole(mnemonic: Mnemonic) -> bool {
    use Mnemonic as M;
    matches!(
        mnemonic,
        M::Fiadd | M::Fimul | M::Fisub | M::Fisubr | M::Fidiv | M::Fidivr
    )
}

/// An `f32` as `f64`. A constant becomes one if it looks the same.
fn longer(value: Value) -> Value {
    if let Value::Decimal { size: 4, bits } = value {
        let short = f32::from_bits(bits as u32);
        let long = f64::from(short);
        if short.to_string() == long.to_string() {
            return decimal(long);
        }
    }
    convert(Conversion::Length, 4, 8, value)
}
