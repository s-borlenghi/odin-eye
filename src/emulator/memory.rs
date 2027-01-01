//! The invented memory of the emulator. It knows who owns each address, so it can say why an access
//! is wrong, and it remembers every change, so that a step can be taken back.

use std::collections::{BTreeMap, HashMap};

use crate::analysis::Program;

const PAGE: u64 = 0x1000;
/// 64 MB. Code from a file must not fill the memory of this computer.
const MOST_PAGES: usize = 16 * 1024;
const MOST_REGIONS: usize = 100_000;
/// What is in memory that nobody has filled yet. A number that is easy to recognise.
pub const NOT_FILLED: u8 = 0xCD;
/// Addresses below are never used, so that they show a pointer that was never set.
const LOWEST: u64 = 0x1_0000;

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Access {
    Read,
    Write,
    Run,
}

/// Why an address cannot be used.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Reason {
    /// Zero or nearly zero: a pointer that leads nowhere.
    Null,
    /// The memory was given back before.
    GivenBack,
    /// Right behind memory that the program asked for.
    Behind,
    /// The stack is full.
    StackFull,
    /// It is there, but may not be changed.
    OnlyReading,
    /// It is there, but it is no code.
    NoCode,
    /// Nothing is there.
    Nothing,
}

/// Why a step is not possible. Nothing of the step has happened then.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Fault {
    Memory {
        address: u64,
        access: Access,
        reason: Reason,
    },
    /// An instruction for 16 bytes needs an address that can be divided by 16.
    Alignment { address: u64 },
    /// Divided by zero, or the result is too big.
    Division,
    /// The program stops itself, for example with `int 3`.
    Interrupt { number: u8 },
    /// The program reports an error of its own and nobody here catches it.
    Exception,
    /// The program used more memory than the emulator gives.
    TooMuchMemory,
    /// The emulator does not know this instruction.
    Unknown,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Owner {
    /// The file, as Windows would load it.
    File,
    Stack,
    /// The program asked for it.
    Heap,
    /// Made by the emulator.
    System,
}

#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub size: u64,
    pub owner: Owner,
    pub can_write: bool,
    pub can_run: bool,
    /// What is in it before anything is written. Not used for the file.
    pub fill: u8,
    pub is_given_back: bool,
}

/// What was there before a step.
#[derive(Debug)]
pub enum Change {
    Bytes {
        address: u64,
        size: u8,
        old: [u8; 16],
    },
    NewRegion(u64),
    GivenBack(u64),
}

#[derive(Debug)]
pub struct Memory {
    pub image_base: u64,
    regions: BTreeMap<u64, Region>,
    /// Only the pages that were used. The others are made when somebody asks.
    pages: HashMap<u64, Box<[u8; PAGE as usize]>>,
    /// Everything that the current step has changed.
    pub changes: Vec<Change>,
}

impl Memory {
    /// The file as Windows would put it into memory. Takes O(s log s) steps for s sections; the
    /// bytes are only read when they are used.
    pub fn new(program: &Program) -> Memory {
        let image_base = program.header.image_base;
        let mut regions = BTreeMap::new();
        let mut add = |address: u32, size: u32, can_write, can_run| {
            let Some(start) = image_base.checked_add(address.into()) else {
                return;
            };
            let size = u64::from(size).next_multiple_of(PAGE);
            if start.checked_add(size).is_some() && size > 0 {
                let region = Region {
                    size,
                    owner: Owner::File,
                    can_write,
                    can_run,
                    fill: 0,
                    is_given_back: false,
                };
                regions.insert(start, region);
            }
        };
        add(0, PAGE as u32, false, false);
        for section in &program.sections {
            let size = match section.memory_size {
                0 => section.file_size,
                size => size,
            };
            add(
                section.address,
                size,
                section.can_write(),
                section.can_run(),
            );
        }
        Memory {
            image_base,
            regions,
            pages: HashMap::new(),
            changes: Vec::new(),
        }
    }

    /// Nothing is between these addresses.
    pub fn is_free(&self, start: u64, size: u64) -> bool {
        let before = self.regions.range(..start).next_back();
        before.is_none_or(|(at, region)| at + region.size <= start)
            && self.regions.range(start..start + size).next().is_none()
    }

    pub fn add_region(&mut self, start: u64, region: Region) -> Result<(), Fault> {
        if self.regions.len() >= MOST_REGIONS {
            return Err(Fault::TooMuchMemory);
        }
        self.regions.insert(start, region);
        self.changes.push(Change::NewRegion(start));
        Ok(())
    }

    /// The memory that was asked for and starts exactly here.
    pub fn block(&self, start: u64) -> Option<&Region> {
        let region = self.regions.get(&start)?;
        (region.owner == Owner::Heap).then_some(region)
    }

    /// Where the last region between two addresses starts, and its size.
    pub fn last_block(&self, from: u64, to: u64) -> Option<(u64, u64)> {
        let (&start, region) = self.regions.range(from..to).next_back()?;
        Some((start, region.size))
    }

    pub fn give_back(&mut self, start: u64) {
        if let Some(region) = self.regions.get_mut(&start) {
            region.is_given_back = true;
            self.changes.push(Change::GivenBack(start));
        }
    }

    fn region_at(&self, address: u64) -> Option<(u64, &Region)> {
        let (&start, region) = self.regions.range(..=address).next_back()?;
        (address - start < region.size).then_some((start, region))
    }

    pub fn owner_of(&self, address: u64) -> Option<Owner> {
        self.region_at(address).map(|(_, region)| region.owner)
    }

    /// How many bytes from here on may be used in this way.
    fn usable(&self, address: u64, access: Access) -> Result<u64, Fault> {
        let wrong = |reason| {
            Err(Fault::Memory {
                address,
                access,
                reason,
            })
        };
        let Some((start, region)) = self.region_at(address) else {
            let before = self.regions.range(..address).next_back();
            let after = self.regions.range(address..).next();
            return wrong(match (before, after) {
                _ if address < LOWEST => Reason::Null,
                (Some((start, region)), _)
                    if region.owner == Owner::Heap && address - start < region.size + PAGE =>
                {
                    Reason::Behind
                }
                (_, Some((start, region)))
                    if region.owner == Owner::Stack && start - address <= 16 * PAGE =>
                {
                    Reason::StackFull
                }
                _ => Reason::Nothing,
            });
        };
        match access {
            _ if region.is_given_back => wrong(Reason::GivenBack),
            Access::Write if !region.can_write => wrong(Reason::OnlyReading),
            Access::Run if !region.can_run => wrong(Reason::NoCode),
            _ => Ok(start + region.size - address),
        }
    }

    fn page(&mut self, program: &Program, number: u64) -> Result<&mut [u8; 4096], Fault> {
        if !self.pages.contains_key(&number) {
            if self.pages.len() >= MOST_PAGES {
                return Err(Fault::TooMuchMemory);
            }
            let mut page = Box::new([0; PAGE as usize]);
            for (place, byte) in page.iter_mut().enumerate() {
                *byte = self.first_byte(program, number * PAGE + place as u64);
            }
            self.pages.insert(number, page);
        }
        let page = self.pages.get_mut(&number);
        page.map(|page| &mut **page).ok_or(Fault::TooMuchMemory)
    }

    /// What is at an address before anything is written there.
    fn first_byte(&self, program: &Program, address: u64) -> u8 {
        match self.region_at(address) {
            Some((_, region)) if region.owner == Owner::File => {
                let distance = (address - self.image_base) as u32;
                let position = match program.layout.position_of(distance) {
                    None if u64::from(distance) < PAGE => Some(distance as usize),
                    position => position,
                };
                let byte = position.and_then(|position| program.bytes.get(position));
                byte.copied().unwrap_or(0)
            }
            Some((_, region)) => region.fill,
            None => 0,
        }
    }

    /// Goes through the pages that hold some bytes.
    fn pieces(
        address: u64,
        size: usize,
    ) -> impl Iterator<Item = (u64, usize, std::ops::Range<usize>)> {
        let mut done = 0;
        std::iter::from_fn(move || {
            (done < size).then(|| {
                let at = address.wrapping_add(done as u64);
                let inside = (at % PAGE) as usize;
                let count = (size - done).min(PAGE as usize - inside);
                done += count;
                (at / PAGE, inside, done - count..done)
            })
        })
    }

    /// All of these bytes may be used in this way.
    pub fn check(&self, address: u64, size: usize, access: Access) -> Result<(), Fault> {
        let mut done = 0;
        while done < size as u64 {
            done += self.usable(address.wrapping_add(done), access)?;
        }
        Ok(())
    }

    pub fn read(&mut self, program: &Program, address: u64, to: &mut [u8]) -> Result<(), Fault> {
        self.check(address, to.len(), Access::Read)?;
        for (page, inside, part) in Self::pieces(address, to.len()) {
            let count = part.len();
            let page = self.page(program, page)?;
            to[part].copy_from_slice(&page[inside..inside + count]);
        }
        Ok(())
    }

    /// The bytes of the next instruction: as many as there are, at most 15.
    pub fn read_code(
        &mut self,
        program: &Program,
        address: u64,
    ) -> Result<([u8; 15], usize), Fault> {
        let mut bytes = [0; 15];
        let mut count = self.usable(address, Access::Run)?.min(15) as usize;
        if count < 15
            && let Ok(more) = self.usable(address.wrapping_add(count as u64), Access::Run)
        {
            count = (count + more.min(15) as usize).min(15);
        }
        for (page, inside, part) in Self::pieces(address, count) {
            let size = part.len();
            let page = self.page(program, page)?;
            bytes[part].copy_from_slice(&page[inside..inside + size]);
        }
        Ok((bytes, count))
    }

    pub fn write(&mut self, program: &Program, address: u64, bytes: &[u8]) -> Result<(), Fault> {
        self.check(address, bytes.len(), Access::Write)?;
        self.put(program, address, bytes)
    }

    /// Writes without asking whether the program may do that.
    pub fn put(&mut self, program: &Program, address: u64, bytes: &[u8]) -> Result<(), Fault> {
        for (number, inside, part) in Self::pieces(address, bytes.len()) {
            for (place, new) in bytes[part].chunks(16).enumerate() {
                let inside = inside + place * 16;
                let page = self.page(program, number)?;
                let now = &mut page[inside..inside + new.len()];
                let mut old = [0; 16];
                old[..new.len()].copy_from_slice(now);
                now.copy_from_slice(new);
                self.changes.push(Change::Bytes {
                    address: number * PAGE + inside as u64,
                    size: new.len() as u8,
                    old,
                });
            }
        }
        Ok(())
    }

    /// Takes changes back, the last one first.
    pub fn undo(&mut self, changes: Vec<Change>) {
        for change in changes.into_iter().rev() {
            match change {
                Change::Bytes { address, size, old } => {
                    let inside = (address % PAGE) as usize;
                    if let Some(page) = self.pages.get_mut(&(address / PAGE)) {
                        page[inside..inside + size as usize].copy_from_slice(&old[..size as usize]);
                    }
                }
                Change::NewRegion(start) => {
                    if let Some(region) = self.regions.remove(&start) {
                        // Another region can come here, with something else in it.
                        let pages = start / PAGE..=(start + region.size) / PAGE;
                        pages.for_each(|page| drop(self.pages.remove(&page)));
                    }
                }
                Change::GivenBack(start) => {
                    if let Some(region) = self.regions.get_mut(&start) {
                        region.is_given_back = false;
                    }
                }
            }
        }
    }

    /// For looking only: what is at an address, if something is there.
    pub fn look(&self, program: &Program, address: u64) -> Option<u8> {
        let (_, region) = self.region_at(address)?;
        if region.is_given_back {
            return None;
        }
        Some(match self.pages.get(&(address / PAGE)) {
            Some(page) => page[(address % PAGE) as usize],
            None => self.first_byte(program, address),
        })
    }
}
