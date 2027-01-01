//! How many arguments the functions of Windows take.
//!
//! The numbers come from the import libraries for 32-bit programs in the Windows SDK. Their names
//! say how many bytes of arguments a function takes, such as `_Sleep@4`. Only functions that many
//! programs use are in the list.

use std::collections::HashMap;
use std::sync::OnceLock;

/// A number, and then the functions with so many arguments.
const LIST: &str = include_str!("arguments.txt");

/// Nothing if the function is not known.
pub fn count_arguments(name: &str) -> Option<u8> {
    static COUNTS: OnceLock<HashMap<&str, u8>> = OnceLock::new();
    let counts = COUNTS.get_or_init(|| {
        let mut count = 0;
        let mut counts = HashMap::new();
        for word in LIST.split_ascii_whitespace() {
            match word.parse() {
                Ok(number) => count = number,
                Err(_) => {
                    counts.insert(word, count);
                }
            }
        }
        counts
    });
    counts.get(name).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_functions_of_windows() {
        assert_eq!(count_arguments("GetLastError"), Some(0));
        assert_eq!(count_arguments("Sleep"), Some(1));
        assert_eq!(count_arguments("CreateFileW"), Some(7));
        assert_eq!(count_arguments("7"), None);
        assert_eq!(count_arguments("my_function"), None);
    }
}
