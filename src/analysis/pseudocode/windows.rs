//! What common functions of Windows give back and take, in simple words. Variables get their names
//! from here: what `CreateFileW` gives back is a `file`.
//!
//! Each line has the name of a function without the `A` or `W` at its end, then the result (or
//! `-` if it says nothing), then the arguments.

use std::collections::HashMap;
use std::sync::OnceLock;

const LIST: &str = include_str!("windows.txt");

pub struct Names {
    pub result: Option<&'static str>,
    pub arguments: Vec<&'static str>,
}

/// Nothing if the function is not in the list.
pub fn names_of(function: &str) -> Option<&'static Names> {
    let known = all();
    let short = function.strip_suffix(['A', 'W']);
    known.get(function).or_else(|| known.get(short?))
}

fn all() -> &'static HashMap<&'static str, Names> {
    static ALL: OnceLock<HashMap<&str, Names>> = OnceLock::new();
    ALL.get_or_init(|| {
        let lines = LIST.lines().filter_map(|line| {
            let mut words = line.split_ascii_whitespace();
            let function = words.next()?;
            let result = words.next().filter(|&word| word != "-");
            let arguments = words.collect();
            Some((function, Names { result, arguments }))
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
        assert_eq!(names_of("CreateFileW").unwrap().result, Some("file"));
        assert_eq!(names_of("CloseHandle").unwrap().arguments, ["handle"]);
        assert!(names_of("my_function").is_none());
        let mut wrong = Vec::new();
        let mut checked = 0;
        for (name, names) in all() {
            let forms = [name.to_string(), format!("{name}A"), format!("{name}W")];
            // Decimal and 64-bit arguments count twice there.
            if let Some(count) = forms.iter().find_map(|form| count_arguments(form)) {
                checked += 1;
                let is_long = *name == "SetFilePointerEx";
                if usize::from(count) != names.arguments.len() + usize::from(is_long) {
                    wrong.push(format!("{name}: {count}, not {}", names.arguments.len()));
                }
            }
        }
        wrong.sort();
        assert_eq!(wrong, [""; 0], "{checked}");
        assert!(checked > 200, "{checked}");
    }
}
