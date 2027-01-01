//! Calculations, and the rules that make them simpler.
//!
//! Every value is a number without a sign that fits into its size. The functions here make new
//! values in their simplest form, so a value that is put into another one is made simpler too.

/// The places of some registers. The order is the one of the processor.
pub const RAX: u8 = 0;
pub const RCX: u8 = 1;
pub const RDX: u8 = 2;
pub const RSP: u8 = 4;
pub const RBP: u8 = 5;
pub const RSI: u8 = 6;
pub const RDI: u8 = 7;
/// The first of the 16 registers for large values, such as `xmm0`.
pub const XMM0: u8 = 16;
pub const FS: u8 = 32;
pub const GS: u8 = 33;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variable {
    Register(u8),
    /// The answer to the question that the instruction at this address asks.
    Flag(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Add,
    Subtract,
    Multiply,
    /// The upper half of a product. The lower one is `Multiply`.
    MultiplyHigh,
    SignedMultiplyHigh,
    Divide,
    Remainder,
    SignedDivide,
    SignedRemainder,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRight,
    SignedShiftRight,
    RotateLeft,
    RotateRight,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    SignedLess,
    SignedLessEqual,
    SignedGreater,
    SignedGreaterEqual,
}

use Operation as Op;

impl Operation {
    pub fn is_question(self) -> bool {
        self.opposite().is_some()
    }

    fn opposite(self) -> Option<Operation> {
        Some(match self {
            Op::Equal => Op::NotEqual,
            Op::NotEqual => Op::Equal,
            Op::Less => Op::GreaterEqual,
            Op::GreaterEqual => Op::Less,
            Op::LessEqual => Op::Greater,
            Op::Greater => Op::LessEqual,
            Op::SignedLess => Op::SignedGreaterEqual,
            Op::SignedGreaterEqual => Op::SignedLess,
            Op::SignedLessEqual => Op::SignedGreater,
            Op::SignedGreater => Op::SignedLessEqual,
            _ => return None,
        })
    }

    pub fn is_signed(self) -> bool {
        matches!(
            self,
            Op::SignedDivide
                | Op::SignedRemainder
                | Op::SignedShiftRight
                | Op::SignedLess
                | Op::SignedLessEqual
                | Op::SignedGreater
                | Op::SignedGreaterEqual
        )
    }

    /// The two sides can change places.
    fn is_even(self) -> bool {
        matches!(
            self,
            Op::Add | Op::Multiply | Op::And | Op::Or | Op::Xor | Op::Equal | Op::NotEqual
        )
    }

    /// The lowest bytes of the result only need the lowest bytes of both sides.
    fn works_on_parts(self) -> bool {
        matches!(
            self,
            Op::Add | Op::Subtract | Op::Multiply | Op::And | Op::Or | Op::Xor
        )
    }

    /// The result for numbers of `size` bytes.
    pub fn calculate(self, size: u8, a: u64, b: u64) -> u64 {
        let bits = u32::from(size) * 8;
        let (x, y) = (signed(size, a), signed(size, b));
        let result = match self {
            Op::Add => a.wrapping_add(b),
            Op::Subtract => a.wrapping_sub(b),
            Op::Multiply => a.wrapping_mul(b),
            Op::MultiplyHigh => ((u128::from(a) * u128::from(b)) >> bits) as u64,
            Op::SignedMultiplyHigh => ((i128::from(x) * i128::from(y)) >> bits) as u64,
            Op::Divide => a.checked_div(b).unwrap_or(0),
            Op::Remainder => a.checked_rem(b).unwrap_or(0),
            Op::SignedDivide => x.checked_div(y).unwrap_or(0) as u64,
            Op::SignedRemainder => x.checked_rem(y).unwrap_or(0) as u64,
            Op::And => a & b,
            Op::Or => a | b,
            Op::Xor => a ^ b,
            Op::ShiftLeft if b >= u64::from(bits) => 0,
            Op::ShiftRight if b >= u64::from(bits) => 0,
            Op::ShiftLeft => a << b,
            Op::ShiftRight => a >> b,
            Op::SignedShiftRight => (x >> b.min(63)) as u64,
            Op::RotateLeft | Op::RotateRight => {
                let steps = (b % u64::from(bits)) as u32;
                let right = if self == Op::RotateRight {
                    steps
                } else {
                    (bits - steps) % bits
                };
                let both = u128::from(a) << bits | u128::from(a);
                (both >> right) as u64
            }
            Op::Equal => (a == b).into(),
            Op::NotEqual => (a != b).into(),
            Op::Less => (a < b).into(),
            Op::LessEqual => (a <= b).into(),
            Op::Greater => (a > b).into(),
            Op::GreaterEqual => (a >= b).into(),
            Op::SignedLess => (x < y).into(),
            Op::SignedLessEqual => (x <= y).into(),
            Op::SignedGreater => (x > y).into(),
            Op::SignedGreaterEqual => (x >= y).into(),
        };
        result & mask(size)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(u64),
    Variable(Variable),
    /// An address on the stack, counted from where the stack pointer was at the start.
    Stack(i64),
    Read {
        size: u8,
        place: Box<Value>,
    },
    /// The lowest bytes.
    Cut {
        size: u8,
        value: Box<Value>,
    },
    /// The lowest `from` bytes, made longer with their sign.
    Signed {
        from: u8,
        to: u8,
        value: Box<Value>,
    },
    /// `whole`, with some of its bytes replaced.
    Insert {
        shift: u8,
        size: u8,
        whole: Box<Value>,
        value: Box<Value>,
    },
    Pair {
        operation: Operation,
        size: u8,
        a: Box<Value>,
        b: Box<Value>,
    },
    /// The second value if the first one is true, or else the third.
    Choose(Box<[Value; 3]>),
    /// Something that is not known, as a text.
    Unknown(String),
}

pub fn mask(size: u8) -> u64 {
    u64::MAX >> (64 - u32::from(size.clamp(1, 8)) * 8)
}

/// The number that these bytes mean if their first bit is a sign.
pub fn signed(size: u8, number: u64) -> i64 {
    let shift = 64 - u32::from(size.clamp(1, 8)) * 8;
    (number << shift) as i64 >> shift
}

pub fn register(place: u8) -> Value {
    Value::Variable(Variable::Register(place))
}

pub fn read(size: u8, place: Value) -> Value {
    let place = Box::new(place);
    Value::Read { size, place }
}

pub fn cut(size: u8, value: Value) -> Value {
    if value.size() <= size {
        return value;
    }
    match value {
        Value::Number(number) => Value::Number(number & mask(size)),
        // Only 32-bit programs do this, and their addresses are not longer.
        Value::Stack(place) if size == 4 => Value::Stack(signed(4, place as u64)),
        Value::Cut { value, .. } => cut(size, *value),
        Value::Signed { from, value, .. } if size <= from => cut(size, *value),
        Value::Signed { from, value, .. } => Value::Signed {
            from,
            to: size,
            value,
        },
        Value::Insert {
            shift: 0,
            size: inner,
            value,
            ..
        } if size <= inner => cut(size, *value),
        Value::Insert {
            shift: 8, whole, ..
        } if size == 1 => cut(size, *whole),
        Value::Read { place, .. } => Value::Read { size, place },
        Value::Pair {
            operation, a, b, ..
        } if operation.works_on_parts() => pair(operation, size, cut(size, *a), cut(size, *b)),
        Value::Pair {
            operation: Op::ShiftLeft,
            a,
            b,
            ..
        } if matches!(*b, Value::Number(_)) => pair(Op::ShiftLeft, size, cut(size, *a), *b),
        Value::Choose(parts) => {
            let [question, yes, no] = *parts;
            choose(question, cut(size, yes), cut(size, no))
        }
        value => Value::Cut {
            size,
            value: Box::new(value),
        },
    }
}

/// The lowest `from` bytes, made longer with their sign.
pub fn extend(from: u8, to: u8, value: Value) -> Value {
    match cut(from, value) {
        Value::Number(number) => Value::Number(signed(from, number) as u64 & mask(to)),
        value => Value::Signed {
            from,
            to,
            value: Box::new(value),
        },
    }
}

pub fn insert(shift: u8, size: u8, whole: Value, value: Value) -> Value {
    if let (Value::Number(whole), Value::Number(value)) = (&whole, &value) {
        let hole = mask(size) << shift;
        return Value::Number(whole & !hole | value << shift & hole);
    }
    if let Value::Number(whole) = whole
        && shift == 0
        && whole & !mask(size) == 0
    {
        return cut(size, value);
    }
    Value::Insert {
        shift,
        size,
        whole: Box::new(whole),
        value: Box::new(value),
    }
}

pub fn choose(question: Value, yes: Value, no: Value) -> Value {
    match question {
        Value::Number(0) => no,
        Value::Number(_) => yes,
        question => Value::Choose(Box::new([question, yes, no])),
    }
}

/// A calculation. Both sides must fit into `size`.
pub fn pair(operation: Operation, size: u8, a: Value, b: Value) -> Value {
    let (a, b) = match (&a, &b) {
        (Value::Number(a), Value::Number(b)) => {
            return Value::Number(operation.calculate(size, *a, *b));
        }
        (Value::Number(_), _) if operation.is_even() => (b, a),
        _ => (a, b),
    };
    if let Value::Number(number) = b {
        match operation {
            // One way to write it is enough.
            Op::Subtract => {
                let number = number.wrapping_neg() & mask(size);
                return pair(Op::Add, size, a, Value::Number(number));
            }
            Op::Add => match a {
                Value::Stack(place) => {
                    // Two big steps can lead once around all 32-bit numbers.
                    let place = place.wrapping_add(signed(size, number));
                    return Value::Stack(signed(size, place as u64));
                }
                Value::Pair {
                    operation: Op::Add,
                    size: inner,
                    a: first,
                    b: second,
                } if inner == size && matches!(*second, Value::Number(_)) => {
                    let sum = pair(Op::Add, size, *second, Value::Number(number));
                    return pair(Op::Add, size, *first, sum);
                }
                _ => {}
            },
            // Nothing is below zero without a sign.
            Op::LessEqual if number == 0 => return pair(Op::Equal, size, a, b),
            Op::Greater if number == 0 => return pair(Op::NotEqual, size, a, b),
            Op::Equal if number == 0 && a.is_question() => return opposite(a),
            Op::NotEqual if number == 0 && a.is_question() => return a,
            _ => {}
        }
        let same = match operation {
            Op::Add | Op::Or | Op::Xor => 0,
            Op::ShiftLeft | Op::ShiftRight | Op::SignedShiftRight => 0,
            Op::RotateLeft | Op::RotateRight => 0,
            Op::Multiply | Op::Divide => 1,
            Op::And => mask(size),
            _ => return new_pair(operation, size, a, Value::Number(number)),
        };
        return match (operation, number) {
            _ if number == same => a,
            (Op::And | Op::Multiply, 0) => Value::Number(0),
            (Op::Or, _) if number == mask(size) => b,
            _ => new_pair(operation, size, a, b),
        };
    }
    if a == b {
        match operation {
            Op::And | Op::Or => return a,
            Op::Xor | Op::Subtract => return Value::Number(0),
            _ => {}
        }
    }
    new_pair(operation, size, a, b)
}

fn new_pair(operation: Operation, size: u8, a: Value, b: Value) -> Value {
    Value::Pair {
        operation,
        size,
        a: Box::new(a),
        b: Box::new(b),
    }
}

/// Turns the answer to a question around.
pub fn opposite(question: Value) -> Value {
    match question {
        Value::Number(number) => Value::Number((number == 0).into()),
        Value::Pair {
            operation,
            size,
            a,
            b,
        } if operation.is_question() => {
            let operation = match operation.opposite() {
                // Twice the opposite is the question itself.
                Some(Op::NotEqual) if a.is_question() && *b == Value::Number(0) => return *a,
                Some(other) => other,
                None => operation,
            };
            new_pair(operation, size, *a, *b)
        }
        question => new_pair(Op::Equal, 1, question, Value::Number(0)),
    }
}

impl Value {
    /// How many bytes the value has at most.
    pub fn size(&self) -> u8 {
        match self {
            Value::Number(number) => [1, 2, 4]
                .into_iter()
                .find(|&size| *number <= mask(size))
                .unwrap_or(8),
            Value::Variable(Variable::Register(place)) if (XMM0..FS).contains(place) => 16,
            Value::Variable(Variable::Register(_)) | Value::Stack(_) => 8,
            Value::Variable(Variable::Flag(_)) | Value::Unknown(_) => 1,
            Value::Read { size, .. } | Value::Cut { size, .. } => *size,
            Value::Signed { to, .. } => *to,
            Value::Insert { whole, .. } => whole.size(),
            Value::Pair { operation, .. } if operation.is_question() => 1,
            Value::Pair { size, .. } => *size,
            Value::Choose(parts) => parts[1].size().max(parts[2].size()),
        }
    }

    /// The value is only 0 or 1.
    pub fn is_question(&self) -> bool {
        match self {
            Value::Pair { operation, .. } => operation.is_question(),
            Value::Variable(Variable::Flag(_)) | Value::Unknown(_) => true,
            _ => false,
        }
    }

    /// Calls `see` with this value and all values inside.
    pub fn each<'a>(&'a self, see: &mut dyn FnMut(&'a Value)) {
        see(self);
        match self {
            Value::Number(_) | Value::Variable(_) | Value::Stack(_) | Value::Unknown(_) => {}
            Value::Read { place: value, .. }
            | Value::Cut { value, .. }
            | Value::Signed { value, .. } => value.each(see),
            Value::Insert { whole, value, .. } => {
                whole.each(see);
                value.each(see);
            }
            Value::Pair { a, b, .. } => {
                a.each(see);
                b.each(see);
            }
            Value::Choose(parts) => parts.iter().for_each(|part| part.each(see)),
        }
    }

    pub fn has(&self, test: impl Fn(&Value) -> bool) -> bool {
        let mut is_found = false;
        self.each(&mut |value| is_found |= test(value));
        is_found
    }

    pub fn mentions(&self, variable: Variable) -> bool {
        self.has(|value| *value == Value::Variable(variable))
    }

    /// How many parts it has.
    pub fn length(&self) -> usize {
        let mut count = 0;
        self.each(&mut |_| count += 1);
        count
    }

    /// Puts other values in the place of variables.
    pub fn replace(self, find: &dyn Fn(Variable) -> Option<Value>) -> Value {
        let inner = |value: Box<Value>| value.replace(find);
        match self {
            Value::Variable(variable) => find(variable).unwrap_or(self),
            Value::Number(_) | Value::Stack(_) | Value::Unknown(_) => self,
            Value::Read { size, place } => read(size, inner(place)),
            Value::Cut { size, value } => cut(size, inner(value)),
            Value::Signed { from, to, value } => extend(from, to, inner(value)),
            Value::Insert {
                shift,
                size,
                whole,
                value,
            } => {
                // `al = 1` is easier to read than a calculation with the whole register.
                let whole = match whole.clone().replace(find) {
                    Value::Number(number) => Value::Number(number),
                    _ => *whole,
                };
                insert(shift, size, whole, inner(value))
            }
            Value::Pair {
                operation,
                size,
                a,
                b,
            } => pair(operation, size, inner(a), inner(b)),
            Value::Choose(parts) => {
                let [question, yes, no] = parts.map(|part| part.replace(find));
                choose(question, yes, no)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(number: u64) -> Value {
        Value::Number(number)
    }

    #[test]
    fn numbers_are_calculated() {
        assert_eq!(pair(Op::Add, 4, number(0xFFFF_FFFF), number(2)), number(1));
        assert_eq!(
            pair(Op::SignedLess, 4, number(0xFFFF_FFFF), number(0)),
            number(1)
        );
        assert_eq!(pair(Op::Less, 4, number(0xFFFF_FFFF), number(0)), number(0));
        assert_eq!(
            pair(Op::SignedShiftRight, 1, number(0x80), number(3)),
            number(0xF0)
        );
        assert_eq!(
            pair(Op::RotateRight, 4, number(0x12), number(4)),
            number(0x2000_0001)
        );
        assert_eq!(pair(Op::RotateLeft, 1, number(0x81), number(1)), number(3));
        assert_eq!(extend(1, 4, number(0x80)), number(0xFFFF_FF80));
        assert_eq!(insert(8, 1, number(0x1234), number(0xFF)), number(0xFF34));
    }

    #[test]
    fn calculations_become_shorter() {
        let twice = pair(
            Op::Subtract,
            8,
            pair(Op::Add, 8, register(RAX), number(5)),
            number(5),
        );
        assert_eq!(twice, register(RAX));
        let place = pair(Op::Add, 8, Value::Stack(-0x28), number(0x20));
        assert_eq!(place, Value::Stack(-8));
        let half = || number(0x8000_0000);
        let place = pair(Op::Add, 4, Value::Stack(0x18), half());
        assert_eq!(pair(Op::Add, 4, place, half()), Value::Stack(0x18));
        assert_eq!(
            cut(4, Value::Stack(0x18 - 0x1_0000_0000)),
            Value::Stack(0x18)
        );
        assert_eq!(cut(4, cut(8, register(RAX))), cut(4, register(RAX)));
    }

    #[test]
    fn a_question_about_a_question_is_one_question() {
        let first = pair(Op::Less, 4, cut(4, register(RAX)), number(5));
        assert_eq!(pair(Op::NotEqual, 1, first.clone(), number(0)), first);
        assert_eq!(opposite(opposite(first.clone())), first);
        let flag = Value::Variable(Variable::Flag(1));
        assert_eq!(opposite(opposite(flag.clone())), flag);
    }
}
