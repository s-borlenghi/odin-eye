//! Finds divisions that the compiler wrote as a multiplication.
//!
//! Dividing is slow, so `x / 7` becomes "multiply with a big number and take the upper half". The
//! number belongs to exactly one divisor, and whether it is right for every `x` can be proved
//! (Granlund and Montgomery, "Division by Invariant Integers using Multiplication", 1994).

use super::value::*;
use Operation as Op;

/// A simpler form of a sum, a difference or a shift, if it has one that says more.
pub fn find_division(operation: Operation, size: u8, a: &Value, b: &Value) -> Option<Value> {
    if size < 4 {
        return rest_of_part(operation, size, a, b);
    }
    match operation {
        Op::Add => half_with_sign(size, a, b)
            .or_else(|| half_with_sign(size, b, a))
            .or_else(|| multiple(size, a, b, 1))
            .or_else(|| multiple(size, b, a, 1)),
        Op::Subtract => rest(size, a, b)
            .or_else(|| half_without_sign(size, a, b))
            .or_else(|| multiple(size, a, b, -1)),
        Op::ShiftRight => unsigned_quotient(size, a, number(b)?),
        Op::SignedShiftRight => by_power(size, a, number(b)?),
        _ => None,
    }
}

fn number(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => Some(*number),
        _ => None,
    }
}

/// Both sides of a calculation of this size.
fn parts(value: &Value, wanted: Operation, wanted_size: u8) -> Option<(&Value, &Value)> {
    match value {
        Value::Pair {
            operation,
            size,
            a,
            b,
        } if *operation == wanted && *size == wanted_size => Some((a, b)),
        _ => None,
    }
}

/// The same with a number at the right side.
fn with_number(value: &Value, wanted: Operation, size: u8) -> Option<(&Value, u64)> {
    let (a, b) = parts(value, wanted, size)?;
    Some((a, number(b)?))
}

/// A product with a number, whichever side it stands on.
fn product(value: &Value, wanted: Operation, size: u8) -> Option<(&Value, u64)> {
    let (a, b) = parts(value, wanted, size)?;
    number(b)
        .map(|by| (a, by))
        .or_else(|| number(a).map(|by| (b, by)))
}

fn new(operation: Operation, size: u8, a: &Value, by: u64) -> Value {
    Value::Pair {
        operation,
        size,
        a: Box::new(a.clone()),
        b: Box::new(Value::Number(by)),
    }
}

/// The divisor for which `x * by >> shift` is the quotient. `free`: so much bigger than necessary
/// the product may be, as a power of two.
fn divisor(by: u128, shift: u32, free: u32, is_signed: bool) -> Option<u64> {
    let one = 1_u128.checked_shl(shift).filter(|_| shift < 127)?;
    if by == 0 || by >= one {
        return None;
    }
    let found = one.div_ceil(by);
    let more = found.checked_mul(by)? - one;
    let is_right = more <= 1 << free && (!is_signed || more > 0);
    (is_right && found > 1 && found < 1 << 63).then_some(found as u64)
}

/// `(y << 3) - y` is `y * 7`.
fn multiple(size: u8, a: &Value, b: &Value, more: i64) -> Option<Value> {
    let (one, by) = match with_number(a, Op::ShiftLeft, size) {
        Some((one, steps)) if steps < u64::from(size) * 8 => (one, 1_u64 << steps),
        _ => product(a, Op::Multiply, size)?,
    };
    (one == b && number(b).is_none()).then(|| {
        let by = by.wrapping_add_signed(more) & mask(size);
        pair(Op::Multiply, size, one.clone(), Value::Number(by))
    })
}

/// `x - x / 7 * 7`
fn rest(size: u8, a: &Value, b: &Value) -> Option<Value> {
    let (quotient, by) = match with_number(b, Op::ShiftLeft, size) {
        Some((quotient, steps)) if steps < u64::from(size) * 8 => (quotient, 1_u64 << steps),
        _ => product(b, Op::Multiply, size)?,
    };
    let kinds = [
        (Op::Divide, Op::Remainder),
        (Op::SignedDivide, Op::SignedRemainder),
    ];
    kinds.into_iter().find_map(|(divide, remainder)| {
        let (whole, divisor) = with_number(quotient, divide, size)?;
        (whole == a && divisor == by).then(|| new(remainder, size, a, by))
    })
}

/// The same if only the lowest bytes are calculated.
fn rest_of_part(operation: Operation, size: u8, a: &Value, b: &Value) -> Option<Value> {
    if operation != Op::Subtract {
        return None;
    }
    let (quotient, by) = product(b, Op::Multiply, size)?;
    let Value::Cut {
        value: quotient, ..
    } = quotient
    else {
        return None;
    };
    let kinds = [
        (Op::Divide, Op::Remainder),
        (Op::SignedDivide, Op::SignedRemainder),
    ];
    kinds.into_iter().find_map(|(divide, remainder)| {
        let whole = quotient.size();
        let (x, divisor) = with_number(quotient, divide, whole)?;
        let is_same = cut(size, x.clone()) == *a && divisor & mask(size) == by && divisor == by;
        is_same.then(|| cut(size, new(remainder, whole, x, divisor)))
    })
}

/// The quotient of a number without a sign.
fn unsigned_quotient(size: u8, a: &Value, shift: u64) -> Option<Value> {
    let bits = u32::from(size) * 8;
    let shift = u32::try_from(shift).ok().filter(|&shift| shift < bits)?;
    // The upper half of the product.
    if let Some((x, by)) = product(a, Op::MultiplyHigh, size) {
        let by = divisor(by.into(), bits + shift, shift, false)?;
        return Some(new(Op::Divide, size, x, by));
    }
    // A number with 33 bits: `((x - high) / 2 + high) >> shift`.
    if let Some((a, b)) = parts(a, Op::Add, size) {
        let both = |half: &Value, high: &Value| {
            let (left, 1) = with_number(half, Op::ShiftRight, size)? else {
                return None;
            };
            let (x, other) = parts(left, Op::Subtract, size)?;
            let (same, by) = product(high, Op::MultiplyHigh, size)?;
            let by = u128::from(by) + (1_u128 << bits);
            let shift = shift + 1;
            (other == high && same == x)
                .then(|| divisor(by, bits + shift, shift, false))?
                .map(|by| new(Op::Divide, size, x, by))
        };
        return both(a, b).or_else(|| both(b, a));
    }
    // A product with 64 bits of a number with 32.
    let (x, by) = with_number(a, Op::Multiply, size)?;
    if size != 8 || x.size() > 4 || shift < 32 || by > mask(4) {
        return None;
    }
    let by = divisor(by.into(), shift, shift - 32, false)?;
    Some(new(Op::Divide, 4, x, by))
}

/// The quotient of a number with a sign, before one is added for numbers below zero.
fn signed_half(size: u8, value: &Value) -> Option<(&Value, u64)> {
    let bits = u32::from(size) * 8;
    if let Value::Cut { size: 4, value } = value
        && size == 4
    {
        let (long, shift) = with_number(value, Op::SignedShiftRight, 8)?;
        let (x, by) = product(long, Op::Multiply, 8)?;
        let Value::Signed {
            from: 4, value: x, ..
        } = x
        else {
            return None;
        };
        let shift = u32::try_from(shift).ok()?;
        let is_right = (32..64).contains(&shift) && by < 1 << 31;
        let by = is_right.then(|| divisor(by.into(), shift, shift - 31, true))??;
        return Some((x, by));
    }
    let (high, shift) = with_number(value, Op::SignedShiftRight, size).unwrap_or((value, 0));
    let shift = u32::try_from(shift).ok().filter(|&shift| shift < bits)?;
    let whole = |high: &Value| product(high, Op::SignedMultiplyHigh, size).map(|(_, by)| by);
    let (x, by) = match parts(high, Op::Add, size) {
        // The number has one bit more than fits, and `x` is added for it.
        Some((a, b)) => {
            let (high, x) = if whole(a).is_some() { (a, b) } else { (b, a) };
            let (same, by) = product(high, Op::SignedMultiplyHigh, size)?;
            if same != x || signed(size, by) >= 0 {
                return None;
            }
            (x, by)
        }
        None => {
            let (x, by) = product(high, Op::SignedMultiplyHigh, size)?;
            if signed(size, by) < 0 {
                return None;
            }
            (x, by)
        }
    };
    let by = divisor(by.into(), bits + shift, shift + 1, true)?;
    Some((x, by))
}

/// `half + (half >> 31)`: one more if the quotient is below zero.
fn half_with_sign(size: u8, sign: &Value, half: &Value) -> Option<Value> {
    let bits = u64::from(size) * 8;
    if let Some((x, by)) = signed_half(size, half) {
        let is_sign = match sign {
            Value::Cut { size: 4, value } if size == 4 => is_long_sign(value, half),
            _ => {
                with_number(sign, Op::ShiftRight, size).is_some_and(|(value, by)| {
                    value == half && by == bits - 1 || {
                        let Some((high, _)) = with_number(half, Op::SignedShiftRight, size) else {
                            return false;
                        };
                        value == high && by == bits - 1
                    }
                }) || is_long_sign(sign, half)
            }
        };
        return is_sign.then(|| new(Op::SignedDivide, size, x, by));
    }
    None
}

/// The sign of a product with 64 bits, whose upper half is the quotient.
fn is_long_sign(sign: &Value, half: &Value) -> bool {
    let Value::Cut { value: half, .. } = half else {
        return false;
    };
    let (Some((product, _)), Some((other, 63))) = (
        with_number(half, Op::SignedShiftRight, 8),
        with_number(sign, Op::ShiftRight, 8),
    ) else {
        return false;
    };
    product == other
}

/// `half - (x >> 31)`: the sign of `x` is -1 or 0.
fn half_without_sign(size: u8, half: &Value, sign: &Value) -> Option<Value> {
    let (x, by) = signed_half(size, half)?;
    let (value, shift) = with_number(sign, Op::SignedShiftRight, size)?;
    (value == x && shift == u64::from(size) * 8 - 1).then(|| new(Op::SignedDivide, size, x, by))
}

/// `(x + (x >> 31 & 7)) >> 3`: a number with a sign, divided by 8.
fn by_power(size: u8, sum: &Value, shift: u64) -> Option<Value> {
    let bits = u64::from(size) * 8;
    if shift == 0 || shift >= bits - 1 {
        return None;
    }
    let (a, b) = parts(sum, Op::Add, size)?;
    let adds = |more: &Value, x: &Value| {
        if with_number(more, Op::ShiftRight, size) == Some((x, bits - 1)) {
            return shift == 1;
        }
        let of_sign =
            |value: &Value| with_number(value, Op::SignedShiftRight, size) == Some((x, bits - 1));
        with_number(more, Op::And, size)
            .is_some_and(|(sign, low)| low == (1 << shift) - 1 && of_sign(sign))
            || with_number(more, Op::ShiftRight, size)
                .is_some_and(|(sign, by)| by == bits - shift && of_sign(sign))
    };
    let x = match (adds(a, b), adds(b, a)) {
        (true, _) => b,
        (_, true) => a,
        _ => return None,
    };
    Some(new(Op::SignedDivide, size, x, 1 << shift))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calculates a value that holds only `rcx`.
    fn calculate(value: &Value, x: u64) -> u64 {
        match value.clone().replace(&|_| Some(Value::Number(x))) {
            Value::Number(number) => number,
            value => panic!("{value:?}"),
        }
    }

    fn samples(size: u8, by: u64) -> Vec<u64> {
        let edges = [0, 1, by, mask(size) / 2, mask(size) / 2 + 1, mask(size)];
        let many = (1..40).map(|n: u64| n.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (n % 37));
        let near = edges
            .into_iter()
            .chain(many)
            .chain((1..30).map(|n| by.wrapping_mul(n)));
        near.flat_map(|n| [n.wrapping_sub(1), n, n.wrapping_add(1)])
            .map(|n| n & mask(size))
            .collect()
    }

    /// Any number in the multiplication: where a division is found, it is the right one.
    #[test]
    fn a_found_division_gives_the_same() {
        let mut found = 0;
        for size in [4_u8, 8] {
            let x = cut(size, register(RCX));
            let bits = u32::from(size) * 8;
            for by in (2..400_u64).chain([641, 1000, 3600, 10_000, 86_400, 1_000_000_007]) {
                for shift in 0..bits.min(12) {
                    for wrong in 0..3_u128 {
                        let big = (1_u128 << (bits + shift)).div_ceil(by.into()) + wrong;
                        if big > mask(size).into() {
                            continue;
                        }
                        let big = Value::Number(big as u64);
                        let step = |operation, a, b| Value::Pair {
                            operation,
                            size,
                            a: Box::new(a),
                            b: Box::new(b),
                        };
                        let down = |operation, value: Value, by: u32| match by {
                            0 => value,
                            by => step(operation, value, Value::Number(by.into())),
                        };
                        let high = step(Op::MultiplyHigh, x.clone(), big.clone());
                        let quotient = down(Op::ShiftRight, high, shift);
                        let mut high = step(Op::SignedMultiplyHigh, x.clone(), big.clone());
                        if signed(size, calculate(&big, 0)) < 0 {
                            high = step(Op::Add, high, x.clone());
                        }
                        let half = down(Op::SignedShiftRight, high, shift);
                        let sign = down(Op::ShiftRight, half.clone(), bits - 1);
                        for long in [quotient, step(Op::Add, sign, half)] {
                            let Value::Pair {
                                operation, a, b, ..
                            } = &long
                            else {
                                continue;
                            };
                            let Some(short) = find_division(*operation, size, a, b) else {
                                continue;
                            };
                            found += 1;
                            for x in samples(size, by) {
                                assert_eq!(
                                    calculate(&long, x),
                                    calculate(&short, x),
                                    "{x:#x}: {long:?} {short:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
        assert!(found > 3_000, "{found}");
    }
}
