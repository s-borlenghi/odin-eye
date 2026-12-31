//! Reads names from a file, and limits how much memory they take.

use super::{Error, Layout};

// A manipulated file could use the same table or name again and again, to fill the memory.
// So what a list needs is counted: its text, and about this much for each entry.
const MOST_MEMORY: usize = 16 * 1024 * 1024;
const ENTRY_MEMORY: usize = 64;
const LONGEST_NAME: usize = 4096;

/// Reads the names of one list.
pub struct NameReader<'a> {
    bytes: &'a [u8],
    layout: &'a Layout,
    memory: usize,
}

impl<'a> NameReader<'a> {
    pub fn new(bytes: &'a [u8], layout: &'a Layout) -> Self {
        NameReader {
            bytes,
            layout,
            memory: 0,
        }
    }

    /// Where a memory address is in the file.
    pub fn position(&self, address: u32) -> Result<usize, Error> {
        self.layout
            .position_of(address)
            .ok_or(Error::BadAddress(address))
    }

    /// Reads a text that ends with a zero byte. The result is safe to print.
    pub fn read(&mut self, address: u32) -> Result<String, Error> {
        let start = self.position(address)?;
        let rest = self.bytes.get(start..).ok_or(Error::TooShort)?;
        let rest = &rest[..rest.len().min(LONGEST_NAME)];
        let end = rest.iter().position(|&byte| byte == 0);
        let name = &rest[..end.ok_or(Error::EndlessName)?];
        let name = name.escape_ascii().to_string();
        self.count(name.len())?;
        Ok(name)
    }

    /// Counts an entry that has no name.
    pub fn count_entry(&mut self) -> Result<(), Error> {
        self.count(0)
    }

    fn count(&mut self, text: usize) -> Result<(), Error> {
        self.memory += ENTRY_MEMORY + text;
        if self.memory > MOST_MEMORY {
            return Err(Error::ListTooLong);
        }
        Ok(())
    }
}
