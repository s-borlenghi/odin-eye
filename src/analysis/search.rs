//! Searches the file for bytes, texts and numbers.

use std::fmt;

/// One machine number has a bit for each byte of the pattern.
const LONGEST: usize = 64;

/// What to look for. Some bytes, or halves of them, may be unknown.
///
/// The search is "Shift-And": for each possible byte value, `fits` says at which places of the
/// pattern it may stand. One step for each byte of the file then follows all possible matches at
/// once. So it takes O(n) steps for n bytes, whatever the pattern and the file look like.
#[derive(Debug)]
pub struct Pattern {
    fits: Box<[u64; 256]>,
    length: usize,
}

#[derive(Debug, PartialEq)]
pub enum PatternError {
    Empty,
    TooLong,
    /// This is neither a byte nor `??`.
    NotAByte(String),
    NotANumber,
}

impl fmt::Display for PatternError {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PatternError::Empty => write!(out, "there is nothing to search for"),
            PatternError::TooLong => write!(out, "at most {LONGEST} bytes can be searched"),
            PatternError::NotAByte(word) => {
                write!(
                    out,
                    "\"{word}\" is not a byte; write for example 48 8B ?? 0?"
                )
            }
            PatternError::NotANumber => write!(out, "this is not a number of that size"),
        }
    }
}

impl std::error::Error for PatternError {}

impl Pattern {
    /// Reads bytes such as `48 8B ?? 0?`. A question mark stands for any half of a byte.
    pub fn from_hex(text: &str) -> Result<Pattern, PatternError> {
        let mut bytes = Vec::new();
        for word in text.split_whitespace() {
            let wrong = || PatternError::NotAByte(word.escape_debug().to_string());
            if word == "?" {
                bytes.push((0, 0));
                continue;
            }
            let halves: Vec<char> = word.chars().collect();
            if halves.len() % 2 != 0 {
                return Err(wrong());
            }
            for pair in halves.as_chunks::<2>().0 {
                let (mut value, mut mask) = (0, 0);
                for &half in pair {
                    let (digit, known) = match half {
                        '?' => (0, 0),
                        _ => (half.to_digit(16).ok_or_else(wrong)? as u8, 0xF),
                    };
                    value = value << 4 | digit;
                    mask = mask << 4 | known;
                }
                bytes.push((value, mask));
            }
        }
        Pattern::new(&bytes)
    }

    /// Looks for a text. `wide` means two bytes for each letter.
    pub fn from_text(text: &str, wide: bool) -> Result<Pattern, PatternError> {
        if wide {
            let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            Pattern::from_bytes(&bytes)
        } else {
            Pattern::from_bytes(text.as_bytes())
        }
    }

    /// Looks for a number with 1, 2, 4 or 8 bytes, written as `255`, `-1` or `0xff`.
    pub fn from_number(text: &str, size: usize) -> Result<Pattern, PatternError> {
        let text = text.trim();
        let hex = text.strip_prefix("0x").or(text.strip_prefix("0X"));
        let number = match hex {
            Some(digits) => i128::from_str_radix(digits, 16),
            None => text.parse(),
        };
        let number = number.map_err(|_| PatternError::NotANumber)?;
        let bits = size as u32 * 8;
        if !(1..=8).contains(&size) || number >= 1 << bits || number < -(1 << (bits - 1)) {
            return Err(PatternError::NotANumber);
        }
        Pattern::from_bytes(&number.to_le_bytes()[..size])
    }

    /// Looks for a decimal number such as `1.5`, stored with 4 or 8 bytes.
    pub fn from_decimal(text: &str, size: usize) -> Result<Pattern, PatternError> {
        let number: f64 = text.trim().parse().map_err(|_| PatternError::NotANumber)?;
        match size {
            4 => Pattern::from_bytes(&(number as f32).to_le_bytes()),
            8 => Pattern::from_bytes(&number.to_le_bytes()),
            _ => Err(PatternError::NotANumber),
        }
    }

    fn from_bytes(bytes: &[u8]) -> Result<Pattern, PatternError> {
        let bytes: Vec<_> = bytes.iter().map(|&byte| (byte, 0xFF)).collect();
        Pattern::new(&bytes)
    }

    /// Each byte with a mask of the bits that are known.
    fn new(bytes: &[(u8, u8)]) -> Result<Pattern, PatternError> {
        if bytes.is_empty() {
            return Err(PatternError::Empty);
        }
        if bytes.len() > LONGEST {
            return Err(PatternError::TooLong);
        }
        let mut fits = Box::new([0_u64; 256]);
        for (value, places) in fits.iter_mut().enumerate() {
            for (place, (byte, mask)) in bytes.iter().enumerate() {
                if value as u8 & mask == *byte {
                    *places |= 1 << place;
                }
            }
        }
        Ok(Pattern {
            fits,
            length: bytes.len(),
        })
    }

    pub fn length(&self) -> usize {
        self.length
    }

    /// The first `most` places in the file where the pattern stands.
    pub fn find(&self, bytes: &[u8], most: usize) -> Vec<u32> {
        let complete = 1_u64 << (self.length - 1);
        let mut found = Vec::new();
        let mut open = 0_u64;
        for (position, &byte) in bytes.iter().enumerate() {
            open = (open << 1 | 1) & self.fits[byte as usize];
            if open & complete != 0 {
                if found.len() == most {
                    break;
                }
                found.push((position + 1 - self.length) as u32);
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(pattern: Result<Pattern, PatternError>, bytes: &[u8]) -> Vec<u32> {
        pattern.unwrap().find(bytes, 100)
    }

    #[test]
    fn finds_bytes_with_unknown_parts() {
        let bytes = [0x48, 0x8B, 0x05, 0x48, 0x8B, 0x15, 0x48, 0x8D, 0x05];
        assert_eq!(find(Pattern::from_hex("48 8B"), &bytes), [0, 3]);
        assert_eq!(find(Pattern::from_hex("48 ?? 05"), &bytes), [0, 6]);
        assert_eq!(find(Pattern::from_hex("488b ?5"), &bytes), [0, 3]);
        assert_eq!(find(Pattern::from_hex("48 8? 0?"), &bytes), [0, 6]);
    }

    #[test]
    fn finds_matches_that_overlap() {
        assert_eq!(find(Pattern::from_text("aa", false), b"aaaa"), [0, 1, 2]);
        let limited = Pattern::from_text("a", false).unwrap();
        assert_eq!(limited.find(b"aaaa", 2), [0, 1]);
    }

    #[test]
    fn finds_texts_and_numbers() {
        assert_eq!(find(Pattern::from_text("ab", true), b"xa\0b\0"), [1]);
        assert_eq!(find(Pattern::from_number("0x102", 2), &[0, 2, 1]), [1]);
        assert_eq!(find(Pattern::from_number("-1", 4), &[0xFF; 4]), [0]);
        assert_eq!(
            find(Pattern::from_decimal("1.0", 4), &[0, 0, 0x80, 0x3F]),
            [0]
        );
        let full = "1".repeat(64);
        assert_eq!(find(Pattern::from_text(&full, false), full.as_bytes()), [0]);
    }

    #[test]
    fn refuses_wrong_patterns() {
        assert_eq!(Pattern::from_hex(" ").unwrap_err(), PatternError::Empty);
        assert!(Pattern::from_hex("4").is_err());
        assert!(Pattern::from_hex("zz").is_err());
        assert!(Pattern::from_hex(&"00".repeat(65)).is_err());
        assert!(Pattern::from_number("256", 1).is_err());
        assert!(Pattern::from_number("-129", 1).is_err());
        assert!(Pattern::from_number("1", 0).is_err());
        assert!(Pattern::from_number("0xffffffffffffffff", 8).is_ok());
    }
}
