//! How many arguments the functions of Windows and Linux take.
//!
//! For Linux this comes from the names in `linux.txt`. The numbers for Windows come from the
//! import libraries for 32-bit programs in the Windows SDK. Their names say how many bytes of
//! arguments a function takes, such as `_Sleep@4`. Only functions that many programs use are in
//! the list.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::names::names_of;
use crate::pe::Format;

/// A number, and then the functions with so many arguments.
const LIST: &str = include_str!("arguments.txt");

/// Nothing if the function is not known.
pub fn count_arguments(format: Format, name: &str) -> Option<u8> {
    if format == Format::Linux {
        let names = names_of(format, name).filter(|names| !names.has_more)?;
        return names.arguments.len().try_into().ok();
    }
    in_list(name).or_else(|| {
        let names = names_of(format, name).filter(|names| !names.has_more)?;
        names.arguments.len().try_into().ok()
    })
}

/// The same for the functions of Windows itself, which remove their arguments from the stack. Those
/// of C do not.
pub fn in_list(name: &str) -> Option<u8> {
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
        let count = |name| count_arguments(Format::Windows, name);
        assert_eq!(count("GetLastError"), Some(0));
        assert_eq!(count("Sleep"), Some(1));
        assert_eq!(count("CreateFileW"), Some(7));
        assert_eq!(count("strncpy"), Some(3));
        assert_eq!(count("printf"), None);
        assert_eq!(in_list("strncpy"), None);
        assert_eq!(count("7"), None);
        assert_eq!(count("my_function"), None);
    }
}
