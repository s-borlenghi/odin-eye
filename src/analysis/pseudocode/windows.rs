//! What common functions of Windows and Linux give back and take, in simple words. Variables get
//! their names from here: what `CreateFileW` gives back is a `file`.
//!
//! Each line has the name of a function, for Windows without the `A` or `W` at its end, then the
//! result (or `-` if it says nothing), then the arguments. `...` means that there can be more.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::pe::Format;

const WINDOWS: &str = include_str!("windows.txt");
const LINUX: &str = include_str!("linux.txt");
const AND_MORE: &str = "...";

pub struct Names {
    pub result: Option<&'static str>,
    pub arguments: Vec<&'static str>,
    /// How many arguments there are depends on the call.
    pub has_more: bool,
}

/// Nothing if the function is not in the list.
pub fn names_of(format: Format, function: &str) -> Option<&'static Names> {
    let known = all(format);
    let short = match format {
        Format::Windows => function.strip_suffix(['A', 'W']),
        Format::Linux => None,
    };
    known.get(function).or_else(|| known.get(short?))
}

fn all(format: Format) -> &'static HashMap<&'static str, Names> {
    static ALL: [OnceLock<HashMap<&str, Names>>; 2] = [OnceLock::new(), OnceLock::new()];
    let (known, list) = match format {
        Format::Windows => (&ALL[0], WINDOWS),
        Format::Linux => (&ALL[1], LINUX),
    };
    known.get_or_init(|| {
        let lines = list.lines().filter_map(|line| {
            let mut words = line.split_ascii_whitespace();
            let function = words.next()?;
            let result = words.next().filter(|&word| word != "-");
            let mut arguments: Vec<_> = words.collect();
            let has_more = arguments.pop_if(|word| *word == AND_MORE).is_some();
            let names = Names {
                result,
                arguments,
                has_more,
            };
            Some((function, names))
        });
        lines.collect()
    })
}

#[cfg(test)]
mod tests {
    use super::super::arguments::count_arguments;
    use super::*;

    #[test]
    fn has_as_many_names_as_arguments() {
        assert_eq!(
            names_of(Format::Windows, "CreateFileW").unwrap().result,
            Some("file")
        );
        assert_eq!(
            names_of(Format::Windows, "CloseHandle").unwrap().arguments,
            ["handle"]
        );
        assert!(names_of(Format::Windows, "my_function").is_none());
        let mut wrong = Vec::new();
        let mut checked = 0;
        for (name, names) in all(Format::Windows) {
            let forms = [name.to_string(), format!("{name}A"), format!("{name}W")];
            // Decimal and 64-bit arguments count twice there.
            if let Some(count) = forms
                .iter()
                .find_map(|form| count_arguments(Format::Windows, form))
            {
                checked += 1;
                let is_long = *name == "SetFilePointerEx";
                if usize::from(count) != names.arguments.len() + usize::from(is_long) {
                    wrong.push(format!("{name}: {count}, not {}", names.arguments.len()));
                }
            }
        }
        assert_eq!(count_arguments(Format::Linux, "connect"), Some(3));
        assert_eq!(count_arguments(Format::Linux, "printf"), None);
        assert_eq!(
            names_of(Format::Linux, "printf").unwrap().arguments,
            ["format"]
        );
        assert!(names_of(Format::Linux, "connectW").is_none());
        assert_eq!(all(Format::Linux).len(), LINUX.lines().count());

        wrong.sort();
        assert_eq!(wrong, [""; 0], "{checked}");
        assert!(checked > 200, "{checked}");
    }
}
