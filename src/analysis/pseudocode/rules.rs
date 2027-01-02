//! How functions call each other. Each system has its own rules: where the arguments are, and which
//! registers a function gives back as they were.

use super::flow::bits;
use super::value::*;

/// The first registers for large numbers, as many as needed.
const LARGE: [u8; 16] = [
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
];
const RSI: u8 = 6;
const RDI: u8 = 7;

pub struct Rules {
    /// The registers for the first arguments in 64-bit programs.
    pub arguments: &'static [u8],
    /// How many decimal numbers can be given in registers.
    decimals: usize,
    /// Each argument has its place: the second one is in `rdx` or in `xmm1`. Otherwise the decimal
    /// numbers are counted for themselves.
    shares_places: bool,
    /// All registers in which a function could get something.
    pub given: u64,
    /// Registers that a called function may change.
    pub changed: u64,
    /// The same only for `xmm0` to `xmm15`, one bit for each.
    pub changed_large: u16,
    /// Of these, the ones that a function must give back as they were.
    pub kept_large: u16,
    /// Results that are not shown at `return`.
    pub results: u64,
    /// Where the first argument on the stack is when a function starts.
    pub first_on_stack: i64,
}

impl Rules {
    /// `rcx`, `rdx`, `r8` and `r9`. On the stack there is room for these four, and then there are the
    /// other arguments.
    pub const WINDOWS: Rules = Rules {
        arguments: &[RCX, RDX, 8, 9],
        decimals: 4,
        shares_places: true,
        given: bits(&[RCX, RDX, 8, 9]) | large(4),
        changed: bits(&[RAX, RCX, RDX, 8, 9, 10, 11]) | large(6),
        changed_large: 0x3F,
        kept_large: !0x3F,
        results: bits(&[XMM0]),
        first_on_stack: 0x28,
    };

    /// `rdi`, `rsi`, `rdx`, `rcx`, `r8` and `r9`. The second half of a large result is in `rdx`.
    pub const LINUX: Rules = Rules {
        arguments: &[RDI, RSI, RDX, RCX, 8, 9],
        decimals: 8,
        shares_places: false,
        given: bits(&[RDI, RSI, RDX, RCX, 8, 9]) | large(8),
        changed: bits(&[RAX, RCX, RDX, RSI, RDI, 8, 9, 10, 11]) | large(16),
        changed_large: 0xFFFF,
        kept_large: 0,
        results: bits(&[XMM0, XMM0 + 1, RDX]),
        first_on_stack: 8,
    };

    /// 32-bit programs, where the arguments are on the stack. Functions often also remove them. Some
    /// get their first ones in `ecx` and `edx`.
    pub const BITS_32: Rules = Rules {
        arguments: &[],
        decimals: 0,
        shares_places: true,
        given: bits(&[RCX, RDX]),
        changed: bits(&[RAX, RCX, RDX, RSP]) | large(8) | 0xFF << MM0,
        changed_large: 0xFF,
        kept_large: 0,
        results: bits(&[XMM0]),
        first_on_stack: 4,
    };

    /// The registers with the arguments of a function, if it uses these at its start.
    pub fn argument_places(&self, is_used: impl Fn(u8) -> bool) -> Vec<u8> {
        let until_last = |places: &[u8], is_used: &dyn Fn(usize) -> bool| {
            let last = (0..places.len()).rposition(is_used);
            places[..last.map_or(0, |last| last + 1)].to_vec()
        };
        let large = &LARGE[..self.decimals];
        if !self.shares_places {
            let mut places = until_last(self.arguments, &|n| is_used(self.arguments[n]));
            places.extend(until_last(large, &|n| is_used(large[n])));
            return places;
        }
        let places = until_last(self.arguments, &|n| {
            is_used(self.arguments[n]) || is_used(large[n])
        });
        let places = places.iter().zip(large);
        places
            .map(|(&place, &large)| {
                let is_large = is_used(large) && !is_used(place);
                if is_large { large } else { place }
            })
            .collect()
    }
}

const fn large(count: u8) -> u64 {
    ((1 << count) - 1) << XMM0
}
