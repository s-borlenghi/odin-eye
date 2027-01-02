//! Makes the names of C++ and Rust readable. Compilers write them in a form without spaces and
//! colons: `_ZN3cat4jumpEv` is `cat::jump`. Arguments and results are left out.

use std::fmt::{self, Write};

use cpp_demangle::{DemangleOptions, ParseOptions, Symbol};

/// Longer names stay as they are. A short name can also stand for an endless one.
const LONGEST_NAME: usize = 2000;
const LONGEST_RESULT: usize = 1000;
/// How deep a name can be nested.
const DEEPEST: u32 = 64;

/// A text that refuses to become too long.
struct Short(String);

impl Write for Short {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len() + text.len() > LONGEST_RESULT {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

/// Other names come back as they are.
pub fn readable(name: &str) -> String {
    if name.len() > LONGEST_NAME {
        return name.to_string();
    }
    let mut short = Short(String::new());
    if let Ok(rust) = rustc_demangle::try_demangle(name) {
        // `#` leaves out the number that keeps equal names different.
        return match write!(short, "{rust:#}") {
            Ok(()) => short.0,
            Err(_) => name.to_string(),
        };
    }
    // Parts that the compiler split off have an ending, such as `.cold`.
    let end = name.find('.').unwrap_or(name.len());
    let (start, ending) = name.split_at(end);
    match translate(start, &mut short) {
        Some(()) => short.0 + ending,
        None => name.to_string(),
    }
}

fn translate(name: &str, short: &mut Short) -> Option<()> {
    if !name.starts_with("_Z") {
        return None;
    }
    let options = ParseOptions::default().recursion_limit(DEEPEST);
    let symbol = Symbol::new_with_options(name, &options).ok()?;
    let options = DemangleOptions::new()
        .no_params()
        .no_return_type()
        .recursion_limit(DEEPEST);
    symbol.structured_demangle(short, &options).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_names_readable() {
        for (name, expected) in [
            ("main", "main"),
            ("_ZN3cat4jumpEv", "cat::jump"),
            ("_ZNK3cat4jumpEv.cold", "cat::jump.cold"),
            ("_ZN3catC2Ei", "cat::cat"),
            ("_Z4jumpi", "jump"),
            ("_ZTV3cat", "vtable for cat"),
            ("_Znwm", "operator new"),
            ("_Z4jumpI3catEvT_", "jump<cat>"),
            ("_ZN4test4main17h0123456789abcdefE", "test::main"),
            (
                "_ZN45_$LT$test..Cat$u20$as$u20$std..fmt..Debug$GT$3fmt17h0123456789abcdefE",
                "<test::Cat as std::fmt::Debug>::fmt",
            ),
            ("_RNvC6_123foo3bar", "123foo::bar"),
        ] {
            assert_eq!(readable(name), expected);
        }
    }

    #[test]
    fn leaves_other_names_alone() {
        let long = format!("_Z{}{}", LONGEST_NAME, "a".repeat(LONGEST_NAME));
        // Each part stands for twice the one before, so this would be a thousand times longer.
        let pairs: String = (0..12).map(|_| "S_".to_string()).collect();
        for name in ["_Z", "_ZN", "_ZN99cat", "_R", ".hidden", "", &long, &pairs] {
            assert_eq!(readable(name), name);
        }
    }
}
