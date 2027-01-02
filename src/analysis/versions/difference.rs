//! Shows line by line what is different in two versions of a function.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use super::compare::image;
use super::compare::{Comparison, Pair};
use crate::analysis::Program;
use crate::analysis::pseudocode::known::Known;
use crate::analysis::pseudocode::{Rust, write_named_rust};

/// Two texts with more differences than this are shown one after the other. The steps grow with
/// the differences, and the memory with their square.
const MOST_DIFFERENCES: usize = 2000;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Change {
    Same,
    Removed,
    Added,
}

#[derive(Debug, PartialEq)]
pub struct ChangedLine {
    pub change: Change,
    pub depth: usize,
    pub text: String,
    /// The instruction that it was made from, in the version that the line is from. A line that
    /// both have is shown as in the new one.
    pub address: Option<u32>,
}

/// The names that the user gave to variables, for the old and the new function.
pub type GivenNames<'a> = [&'a HashMap<String, String>; 2];

/// Both versions of a function as Rust, and what is different. Lines are the same if only their
/// addresses are others. `old` should have its names from `Comparison::name_like_new`.
pub fn show_difference(
    comparison: &Comparison,
    old: &Program,
    new: &Program,
    pair: Pair,
    given: GivenNames,
) -> Vec<ChangedLine> {
    let write = |program: &Program, start: u32, given: &HashMap<String, String>| {
        let function = program.code.function_at(start);
        let function = function.filter(|function| function.start == start);
        // Without the names of structures, which only one of the versions has.
        function.map_or_else(Rust::default, |function| {
            write_named_rust(program, function, given, &Known::default())
        })
    };
    let before = write(old, pair.old, given[0]);
    let after = write(new, pair.new, given[1]);

    let new_places: std::collections::HashSet<u32> = comparison.data.values().copied().collect();
    let base = |program: &Program| program.header.image_base;
    let place_in_old = |value: u64| {
        let address = u32::try_from(value - base(old)).ok()?;
        comparison.new_place_of_data(address)
    };
    let place_in_new = |value: u64| {
        let address = u32::try_from(value - base(new)).ok()?;
        new_places.contains(&address).then_some(address)
    };
    let before_words = read_lines(&before, &image(old), &place_in_old);
    let after_words = read_lines(&after, &image(new), &place_in_new);
    let hashes = |lines: &[Words]| -> Vec<u64> {
        lines
            .iter()
            .map(|line| {
                let mut hasher = DefaultHasher::new();
                line.text.hash(&mut hasher);
                hasher.finish()
            })
            .collect()
    };
    let same = align(&hashes(&before_words), &hashes(&after_words));

    // Variables are numbered, so one more at the start changes all numbers. They are the same if
    // they nearly always stand at the same place.
    let mut votes: HashMap<(&str, &str), usize> = HashMap::new();
    for &(a, b) in &same {
        let variables = before_words[a].variables.iter();
        for (a, b) in variables.zip(&after_words[b].variables) {
            *votes.entry((a, b)).or_default() += 1;
        }
    }
    let mut votes: Vec<_> = votes.into_iter().collect();
    votes.sort_unstable_by_key(|&(names, count)| (std::cmp::Reverse(count), names));
    let (mut to_new, mut to_old) = (HashMap::new(), HashMap::new());
    for ((a, b), _) in votes {
        if !to_new.contains_key(a) && !to_old.contains_key(b) {
            to_new.insert(a, b);
            to_old.insert(b, a);
        }
    }
    let same = same.into_iter().filter(|&(a, b)| {
        let variables = before_words[a].variables.iter();
        variables
            .zip(&after_words[b].variables)
            .all(|(a, b)| to_new.get(a.as_str()) == Some(&b.as_str()))
    });

    let mut lines = Vec::new();
    let mut add = |rust: &Rust, places: std::ops::Range<usize>, change| {
        for line in &rust.lines[places] {
            lines.push(ChangedLine {
                change,
                depth: line.depth,
                text: line.text.clone(),
                address: line.address,
            });
        }
    };
    let (mut a, mut b) = (0, 0);
    let end = (before.lines.len(), after.lines.len());
    for (next_a, next_b) in same.chain([end]) {
        add(&before, a..next_a, Change::Removed);
        add(&after, b..next_b, Change::Added);
        if next_b < end.1 {
            add(&after, next_b..next_b + 1, Change::Same);
        }
        (a, b) = (next_a + 1, next_b + 1);
    }
    lines
}

/// A line of Rust without what is different in each version anyway.
struct Words {
    text: String,
    variables: Vec<String>,
}

fn read_lines(
    rust: &Rust,
    image: &std::ops::Range<u64>,
    place_of: &impl Fn(u64) -> Option<u32>,
) -> Vec<Words> {
    let is_variable = |word: &str| {
        let variables = &rust.variables;
        variables
            .binary_search_by(|variable| variable.word.as_str().cmp(word))
            .is_ok()
    };
    let lines = rust.lines.iter();
    lines
        .map(|line| {
            let mut words = Words {
                text: format!("{} ", line.depth),
                variables: Vec::new(),
            };
            let mut rest = line.text.as_str();
            while let Some(letter) = rest.chars().next() {
                let is_word = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
                let size = match is_word(letter) {
                    true => rest.find(|letter| !is_word(letter)).unwrap_or(rest.len()),
                    false => letter.len_utf8(),
                };
                let (word, after) = rest.split_at(size);
                rest = after;
                if is_variable(word) {
                    words.text.push('$');
                    words.variables.push(word.to_string());
                    continue;
                }
                // An address stands alone, or at the end of a name such as `at_140001000`.
                // Names of functions are the same only for the same function: see `name_like_new`.
                let is_function = ["sub_", "part_", "old_"]
                    .iter()
                    .any(|n| word.starts_with(n));
                let digits = word.rfind(['x', '_']).filter(|_| !is_function);
                let digits = digits.map(|place| place + 1);
                let value = digits.and_then(|d| u64::from_str_radix(&word[d..], 16).ok());
                match (digits, value.filter(|value| image.contains(value))) {
                    (Some(digits), Some(value)) => {
                        words.text.push_str(&word[..digits]);
                        match place_of(value) {
                            Some(place) => words.text.push_str(&format!("@{place:x}")),
                            None => words.text.push('@'),
                        }
                    }
                    _ => words.text.push_str(word),
                }
            }
            words
        })
        .collect()
}

/// The places in two lists that stay the same, in order, so that as little as possible is
/// different. This is the algorithm of Myers: O((n + m) d) steps for d differences.
pub(super) fn align(old: &[u64], new: &[u64]) -> Vec<(usize, usize)> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[start..], &new[start..]);
    let ends = old.iter().rev().zip(new.iter().rev());
    let end = ends.take_while(|(a, b)| a == b).count();
    let (n, m) = (old.len() - end, new.len() - end);

    let mut same: Vec<(usize, usize)> = (0..start).map(|place| (place, place)).collect();
    let middle = align_middle(&old[..n], &new[..m]).into_iter();
    same.extend(middle.map(|(a, b)| (start + a, start + b)));
    same.extend((0..end).map(|place| (start + n + place, start + m + place)));
    same
}

fn align_middle(old: &[u64], new: &[u64]) -> Vec<(usize, usize)> {
    let (n, m) = (old.len() as isize, new.len() as isize);
    if n == 0 || m == 0 {
        return Vec::new();
    }
    let most = (n + m).min(MOST_DIFFERENCES as isize);
    // How far down the old list one can be after d differences, for each distance between the two
    // places. Only distances from -d to d are possible.
    let mut furthest = vec![0_isize; 2 * most as usize + 3];
    let middle = most + 1;
    let mut rounds: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'search: for d in 0..=most {
        rounds.push(furthest[(middle - d) as usize..=(middle + d) as usize].to_vec());
        for k in (-d..=d).step_by(2) {
            let at = (middle + k) as usize;
            let is_down = k == -d || k != d && furthest[at - 1] < furthest[at + 1];
            let mut x = match is_down {
                true => furthest[at + 1],
                false => furthest[at - 1] + 1,
            };
            while x < n && x - k < m && x >= 0 && old[x as usize] == new[(x - k) as usize] {
                x += 1;
            }
            furthest[at] = x;
            if x >= n && x - k >= m {
                found = Some(d);
                break 'search;
            }
        }
    }
    let Some(last) = found else {
        return Vec::new();
    };

    // The way back, from the end to the start.
    let mut same = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=last).rev() {
        let before = |k: isize| {
            let round = &rounds[d as usize];
            round.get(usize::try_from(k + d).ok()?).copied()
        };
        let k = x - y;
        let (from_x, from_y) = if d == 0 {
            (0, 0)
        } else {
            let (down, right) = (before(k + 1), before(k - 1));
            let is_down = k == -d || k != d && right < down;
            let from = if is_down { k + 1 } else { k - 1 };
            let from_x = before(from).unwrap_or(0);
            (from_x, from_x - from)
        };
        while x > from_x && y > from_y && old[(x - 1) as usize] == new[(y - 1) as usize] {
            x -= 1;
            y -= 1;
            same.push((x as usize, y as usize));
        }
        (x, y) = (from_x, from_y);
    }
    same.reverse();
    same
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The longest common part, calculated in the simple and slow way.
    fn longest(old: &[u64], new: &[u64]) -> usize {
        let mut row = vec![0; new.len() + 1];
        for a in old {
            let mut corner = 0;
            for (place, b) in new.iter().enumerate() {
                let above = row[place + 1];
                row[place + 1] = match a == b {
                    true => corner + 1,
                    false => above.max(row[place]),
                };
                corner = above;
            }
        }
        row[new.len()]
    }

    #[test]
    fn as_little_as_possible_is_different() {
        let mut seed = 7_u64;
        let mut next = |below: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        for round in 0..3000 {
            let letters = 1 + round % 5;
            let mut list = |_| {
                let size = next(14);
                (0..size).map(|_| next(letters)).collect::<Vec<u64>>()
            };
            let (old, new) = (list(0), list(1));
            let same = align(&old, &new);
            assert!(
                same.iter().all(|&(a, b)| old[a] == new[b]),
                "{old:?} {new:?}"
            );
            assert!(same.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
            assert_eq!(same.len(), longest(&old, &new), "{old:?} {new:?}");
        }
    }

    #[test]
    fn lists_without_anything_in_common_end_soon() {
        let old: Vec<u64> = (0..50_000).collect();
        let new: Vec<u64> = (50_000..100_000).collect();
        assert!(align(&old, &new).is_empty());
    }
}
