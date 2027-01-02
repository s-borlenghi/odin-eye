//! Finds readable texts.

const SHORTEST: usize = 5;
/// Where a file says that it has only numbers.
pub(super) const SHORTEST_IN_LIST: u32 = 12;
pub(super) const MOST_TEXTS: usize = 1_000_000;

/// A readable text. Only its place is kept, so a million of them take 12 MB.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Text {
    /// Where it is in the file.
    pub position: u32,
    /// How many letters it has.
    pub length: u32,
    /// Whether each letter takes two bytes, as Windows likes it.
    pub wide: bool,
}

impl Text {
    pub fn size(&self) -> u32 {
        self.length * if self.wide { 2 } else { 1 }
    }

    /// The text itself, at most `most` letters. It has only ordinary letters and is safe to print.
    pub fn read(&self, bytes: &[u8], most: usize) -> String {
        let step = if self.wide { 2 } else { 1 };
        bytes[self.position as usize..]
            .iter()
            .step_by(step)
            .take(most.min(self.length as usize))
            .map(|&byte| byte as char)
            .collect()
    }
}

/// All texts, sorted by their position. Each byte is looked at a fixed number of times: O(n).
///
/// Machine code has many letters by chance. `is_wanted` can sort them out before they are counted.
pub fn find_texts(bytes: &[u8], is_wanted: impl Fn(&Text) -> bool) -> Vec<Text> {
    let mut texts = Vec::new();
    let mut start = 0;
    while start < bytes.len() && texts.len() < MOST_TEXTS {
        if !is_letter(bytes[start]) {
            start += 1;
            continue;
        }

        let wide = bytes[start..]
            .as_chunks::<2>()
            .0
            .iter()
            .take_while(|pair| is_letter(pair[0]) && pair[1] == 0)
            .count();
        let narrow = if wide > 0 {
            1
        } else {
            let rest = bytes[start..].iter();
            rest.take_while(|&&byte| is_letter(byte)).count()
        };

        let length = wide.max(narrow);
        if length >= SHORTEST {
            let text = Text {
                position: start as u32,
                length: length as u32,
                wide: wide > 0,
            };
            if is_wanted(&text) {
                texts.push(text);
            }
            start += if wide > 0 { wide * 2 } else { narrow };
        } else {
            // The last letter may be the first one of a text with two bytes for each letter.
            start += (narrow - 1).max(1);
        }
    }
    texts
}

/// The text that this file position is in.
pub fn text_at(texts: &[Text], position: u32) -> Option<Text> {
    let after = texts.partition_point(|text| text.position <= position);
    let text = *texts[..after].last()?;
    (position - text.position < text.size()).then_some(text)
}

fn is_letter(byte: u8) -> bool {
    byte == b' ' || byte.is_ascii_graphic()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_both_kinds() {
        let mut bytes = b"\x01Hello world\0abc\0".to_vec();
        bytes.extend("ab".bytes());
        bytes.extend("Wide text".bytes().flat_map(|letter| [letter, 0]));
        let texts = find_texts(&bytes, |_| true);

        let found: Vec<_> = texts.iter().map(|text| text.read(&bytes, 100)).collect();
        assert_eq!(found, ["Hello world", "Wide text"]);
        assert!(!texts[0].wide);
        assert!(texts[1].wide);
        assert_eq!(texts[0].read(&bytes, 5), "Hello");
    }

    #[test]
    fn finds_the_text_around_a_position() {
        let texts = find_texts(b"\0Hello\0", |_| true);
        assert_eq!(text_at(&texts, 0), None);
        assert_eq!(text_at(&texts, 1), Some(texts[0]));
        assert_eq!(text_at(&texts, 5), Some(texts[0]));
        assert_eq!(text_at(&texts, 6), None);
    }

    #[test]
    fn survives_the_end_of_the_file() {
        assert_eq!(find_texts(b"", |_| true), []);
        assert_eq!(find_texts(b"a", |_| true), []);
        assert_eq!(find_texts(b"abcde", |_| true).len(), 1);
    }
}
