//! Turns memory addresses into file positions and back.

use super::Section;

/// A part of the file that is copied into memory as it is.
#[derive(Debug, Clone, Copy)]
struct Span {
    address: u32,
    position: u32,
    size: u32,
    can_write: bool,
}

/// Where everything is. The parts are sorted, so that each question takes O(log n) steps for
/// n sections: a program with thousands of sections cannot make the tool slow.
#[derive(Debug, Default)]
pub struct Layout {
    by_address: Vec<Span>,
    by_position: Vec<Span>,
}

impl Layout {
    pub fn new(sections: &[Section]) -> Layout {
        let mut by_address: Vec<Span> = sections
            .iter()
            .filter(|section| section.file_size > 0)
            .map(|section| Span {
                address: section.address,
                position: section.file_position,
                size: section.file_size,
                can_write: section.can_write(),
            })
            .collect();
        let mut by_position = by_address.clone();
        by_address.sort_by_key(|span| span.address);
        by_position.sort_by_key(|span| span.position);
        Layout {
            by_address,
            by_position,
        }
    }

    /// Where a memory address is in the file. `None` if the file does not hold it.
    pub fn position_of(&self, address: u32) -> Option<usize> {
        let (span, distance) = find(&self.by_address, address, |span| span.address)?;
        Some(span.position as usize + distance as usize)
    }

    /// The bytes at a memory address, if all of them come from one part of the file that the
    /// program cannot change.
    pub fn constant<'a>(&self, file: &'a [u8], address: u32, size: u32) -> Option<&'a [u8]> {
        let (span, distance) = find(&self.by_address, address, |span| span.address)?;
        if span.can_write || span.size - distance < size {
            return None;
        }
        let position = span.position as usize + distance as usize;
        file.get(position..)?.get(..size as usize)
    }

    /// Where a file position is in memory. `None` if it is not copied there.
    pub fn address_of(&self, position: u32) -> Option<u32> {
        let (span, distance) = find(&self.by_position, position, |span| span.position)?;
        span.address.checked_add(distance)
    }
}

/// The last part that starts at or before `place`, and how far into it that is.
fn find(spans: &[Span], place: u32, start: impl Fn(&Span) -> u32) -> Option<(Span, u32)> {
    let after = spans.partition_point(|span| start(span) <= place);
    let span = spans[..after].last()?;
    let distance = place - start(span);
    (distance < span.size).then_some((*span, distance))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(address: u32, file_position: u32, file_size: u32) -> Section {
        Section {
            name: String::new(),
            address,
            memory_size: file_size,
            file_position,
            file_size,
            flags: 0,
        }
    }

    #[test]
    fn turns_addresses_into_positions_and_back() {
        // Not in the order of their addresses, and one that is only in memory.
        let layout = Layout::new(&[
            section(0x3000, 0x200, 0x100),
            section(0x1000, 0x400, 0x200),
            section(0x5000, 0, 0),
        ]);

        assert_eq!(layout.position_of(0x1000), Some(0x400));
        assert_eq!(layout.position_of(0x11FF), Some(0x5FF));
        assert_eq!(layout.position_of(0x1200), None);
        assert_eq!(layout.position_of(0x3010), Some(0x210));
        assert_eq!(layout.position_of(0x0FFF), None);
        assert_eq!(layout.position_of(0x5000), None);

        assert_eq!(layout.address_of(0x210), Some(0x3010));
        assert_eq!(layout.address_of(0x400), Some(0x1000));
        assert_eq!(layout.address_of(0x100), None);
    }

    #[test]
    fn only_bytes_that_cannot_change_are_constant() {
        let section = |address, flags| Section {
            name: String::new(),
            address,
            memory_size: 8,
            file_position: address - 0x1000,
            file_size: 8,
            flags,
        };
        let layout = Layout::new(&[section(0x1000, 0x4000_0000), section(0x1008, 0xC000_0000)]);
        let file: Vec<u8> = (0..16).collect();
        assert_eq!(layout.constant(&file, 0x1004, 4), Some(&[4, 5, 6, 7][..]));
        assert_eq!(layout.constant(&file, 0x1005, 4), None);
        assert_eq!(layout.constant(&file, 0x1008, 4), None);
        assert_eq!(layout.constant(&file[..6], 0x1004, 4), None);
    }
}
