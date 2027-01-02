//! Everything that is known about one file.

use std::collections::HashMap;

use iced_x86::Mnemonic;

use super::code::listing::instruction_at;
use super::code::start::find_main;
use super::code::{Code, Reference, is_readable, read_code};
use super::recognise::known::recognise;
use super::texts::{MOST_TEXTS, SHORTEST_IN_LIST, Text, find_texts, text_at};
use crate::pe::{
    Error, Export, Format, Function, Header, Layout, Library, LoadConfig, Machine, Section,
    Signature, ThreadData,
};
use crate::read_contents;

pub struct Program {
    pub bytes: Vec<u8>,
    pub header: Header,
    pub sections: Vec<Section>,
    pub layout: Layout,
    /// Also the libraries that are loaded later; they come last.
    pub imports: Vec<Library>,
    pub exports: Vec<Export>,
    /// The time in the header can be a time.
    pub has_real_time: bool,
    /// Only what the file says. Nobody checked it.
    pub signature: Option<Signature>,
    pub texts: Vec<Text>,
    pub code: Code,
    /// Places that belong to the protection of Windows and not to the program.
    pub load_config: LoadConfig,
    /// Places in data that the loader fills with an address of the same file, and the address.
    pub addresses: Vec<(u32, u32)>,
    /// Of these, the ones that the program cannot change.
    pub pointers: HashMap<u32, u32>,
    /// More places for the addresses of imported functions, with their names.
    pub other_slots: Vec<(u32, String)>,
    /// The variables that each thread has for itself.
    pub thread_data: Option<ThreadData>,
    /// Where the last part of the file ends, if its headers say that.
    pub file_end: Option<usize>,
    /// Where the code of the author starts, if that is certain. The start address of the header
    /// leads to code of the compiler.
    pub main: Option<u32>,
    /// What could not be read. Malware is often damaged on purpose; the rest is still useful.
    pub problems: Vec<String>,
    /// For each place with the address of an import, which library it is from.
    slots: HashMap<u32, usize>,
    /// Names from the file.
    names: HashMap<u32, String>,
    /// Names that the user gave. They count more.
    given_names: HashMap<u32, String>,
    /// Functions of well-known libraries that were built into the program, sorted.
    library_functions: Vec<u32>,
    /// Small functions that only jump to an import, sorted.
    bridges: Vec<u32>,
}

impl Program {
    pub fn read(bytes: Vec<u8>) -> Result<Program, Error> {
        if u32::try_from(bytes.len()).is_err() {
            return Err(Error::TooBig);
        }
        let mut contents = read_contents(&bytes)?;
        if !is_readable(&contents.header) {
            contents.problems.push(
                "Only code for Intel, AMD and 64-bit ARM processors can be shown.".to_string(),
            );
        }

        let code = read_code(&bytes, &contents);
        let texts = find_texts(&bytes, |text| {
            // Lists of numbers have many short texts by chance. A long one may be hidden there.
            let lists = &contents.extra.lists;
            let after = lists.partition_point(|list| list.0 <= text.position);
            let is_in_list = lists[..after].last().is_some_and(|l| text.position < l.1);
            if is_in_list && text.length < SHORTEST_IN_LIST {
                return false;
            }
            let address = contents.layout.address_of(text.position);
            address.is_none_or(|address| !code.has_instructions(address, text.size()))
        });
        if texts.len() == MOST_TEXTS {
            let problem = format!("Only the first {MOST_TEXTS} texts are shown.");
            contents.problems.push(problem);
        }
        let mut program = Program {
            slots: slots_of(&contents.imports),
            has_real_time: contents.has_real_time,
            signature: contents.signature,
            texts,
            bytes,
            header: contents.header,
            sections: contents.sections,
            layout: contents.layout,
            imports: contents.imports,
            exports: contents.exports,
            code,
            load_config: contents.load_config,
            addresses: contents.addresses,
            pointers: contents.extra.pointers,
            other_slots: contents.extra.other_slots,
            thread_data: contents.extra.thread_data,
            file_end: contents.extra.end,
            main: None,
            problems: contents.problems,
            names: contents.extra.names,
            given_names: HashMap::new(),
            library_functions: contents.extra.not_own,
            bridges: Vec::new(),
        };
        program.find_names();
        program.main = find_main(&program, contents.extra.main);
        if program.header.format == Format::Windows {
            program.name_library_functions();
        }
        if let Some(main) = program.main {
            program
                .names
                .entry(main)
                .or_insert_with(|| "main".to_string());
        }
        Ok(program)
    }

    /// The code is for ARM processors, not for those of Intel and AMD.
    pub fn has_arm_code(&self) -> bool {
        self.header.machine == Machine::Arm64
    }

    /// Collects the names that the lists of the file have.
    fn find_names(&mut self) {
        let mut names = std::mem::take(&mut self.names);
        // The names that Microsoft uses for the parts of the protection.
        for &address in &self.load_config.checks {
            names.insert(address, "__guard_check_icall_fptr".to_string());
        }
        for &address in &self.load_config.dispatches {
            names.insert(address, "__guard_dispatch_icall_fptr".to_string());
        }
        if let Some(cookie) = self.load_config.cookie {
            names.insert(cookie, "__security_cookie".to_string());
            for reference in self.code.references_to(cookie) {
                let function = self.code.function_at(reference.from);
                // Only one function starts by comparing with it. The others copy it.
                if function.is_some_and(|function| function.start == reference.from)
                    && instruction_at(self, reference.from)
                        .is_some_and(|instruction| instruction.mnemonic() == Mnemonic::Cmp)
                {
                    let name = "__security_check_cookie".to_string();
                    names.insert(reference.from, name);
                }
            }
        }
        for library in &self.imports {
            for (function, slot) in library.places() {
                let name = match function {
                    Function::Name(name) => name.clone(),
                    Function::Number(number) => format!("{}#{number}", library.name),
                };
                names.insert(slot, name);
            }
        }

        // Small functions that only jump to an import take its name.
        for function in &self.code.functions {
            let references = self.code.references_from(function.start, function.end);
            let is_jump = function.end - function.start <= 8;
            if let ([only], true) = (references, is_jump)
                && let Some(name) = names.get(&only.to)
                && only.from == function.start
                && only.kind == super::ReferenceKind::Jump
            {
                names.insert(function.start, name.clone());
                self.bridges.push(function.start);
            }
            // On ARM the address is loaded first, so there is more than one instruction.
            if let [first, .., last] = references
                && self.has_arm_code()
                && function.end - function.start <= 16
                && references.iter().all(|reference| reference.to == first.to)
                && last.kind == super::ReferenceKind::Jump
                && let Some(name) = names.get(&first.to)
            {
                names.insert(function.start, name.clone());
                self.bridges.push(function.start);
            }
            // On Linux the reader has named them. They can begin with an instruction for protection.
            if let [only] = references
                && self.header.format == Format::Linux
                && self.is_library_function(function.start)
                && self.slots.contains_key(&only.to)
                && names.get(&only.to) == names.get(&function.start)
            {
                self.bridges.push(function.start);
            }
        }
        self.bridges.sort_unstable();
        self.bridges.dedup();

        if self.header.start_address != 0 {
            let start = self.header.start_address;
            if self.header.format == Format::Windows || !names.contains_key(&start) {
                names.insert(start, "start".to_string());
            }
        }
        // The reader for Linux has named them already.
        let exports = self.exports.iter();
        let is_windows = self.header.format == Format::Windows;
        for export in exports.filter(|e| is_windows && e.forward.is_none()) {
            if let Some(name) = &export.name {
                names.insert(export.address, name.clone());
            }
        }
        self.names = names;
    }

    /// Gives the functions of well-known libraries their names. What the file says counts more.
    /// Takes O(n) steps for n bytes of code.
    fn name_library_functions(&mut self) {
        // The list only has functions for Intel and AMD.
        if self.has_arm_code() {
            return;
        }
        let sections = self.sections.iter();
        let ends = sections.map(|section| section.address.saturating_add(section.memory_size));
        let base = self.header.image_base;
        let inside = base..base.saturating_add(ends.max().unwrap_or(0).into());
        for function in &self.code.functions {
            let position = self.layout.position_of(function.start);
            let code = position.and_then(|position| self.bytes.get(position..));
            let name = code.and_then(|code| recognise(code, self.header.kind, inside.clone()));
            if let Some(name) = name
                && !function.is_part
            {
                self.library_functions.push(function.start);
                let names = self.names.entry(function.start);
                names.or_insert_with(|| name.to_string());
            }
        }
    }

    /// Everything that uses an address. Many compilers call an import through a small function that
    /// only jumps there. That one is not interesting: the places that use it are.
    pub fn uses_of(&self, address: u32) -> impl Iterator<Item = &Reference> {
        let references = self.code.references_to(address).iter();
        references.flat_map(move |reference| {
            let function = self.code.function_at(reference.from);
            let bridge = function
                .filter(|f| f.start != address && self.bridges.binary_search(&f.start).is_ok());
            match bridge {
                Some(bridge) => self.code.references_to(bridge.start),
                None => std::slice::from_ref(reference),
            }
        })
    }

    /// The function that starts here belongs to a well-known library and not to the program itself.
    pub fn is_library_function(&self, address: u32) -> bool {
        self.library_functions.binary_search(&address).is_ok()
    }

    /// The name of exactly this address, if it has one.
    pub fn name_of(&self, address: u32) -> Option<String> {
        let name = self.given_names.get(&address);
        if let Some(name) = name.or_else(|| self.names.get(&address)) {
            return Some(name.clone());
        }
        let function = self.code.function_at(address)?;
        let kind = if function.is_part { "part" } else { "sub" };
        let place = self.header.image_base.wrapping_add(address.into());
        (function.start == address).then(|| format!("{kind}_{place:x}"))
    }

    /// The library of the function whose address stands here while the program runs.
    pub(super) fn library_at(&self, address: u32) -> Option<&Library> {
        self.imports.get(*self.slots.get(&address)?)
    }

    /// Gives an address a name, or takes it back.
    pub fn set_name(&mut self, address: u32, name: Option<String>) {
        match name {
            Some(name) => self.given_names.insert(address, name),
            None => self.given_names.remove(&address),
        };
    }

    /// The text that stands at an address.
    pub fn text_at(&self, address: u32) -> Option<Text> {
        let position = self.layout.position_of(address)?;
        text_at(&self.texts, position.try_into().ok()?)
    }
}

fn slots_of(imports: &[Library]) -> HashMap<u32, usize> {
    let libraries = imports.iter().enumerate();
    let slots =
        libraries.flat_map(|(place, library)| library.slots.iter().map(move |&s| (s, place)));
    slots.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::code::testing::code_file;
    use crate::elf::testing::small_elf;
    use crate::pe::Kind;
    use crate::pe::testing::put;
    use crate::pe::testing::small_file;

    #[test]
    fn names_come_from_the_file_or_the_user() {
        // call 1110; ret; ...; 1110: jmp [first import]
        let mut code = vec![0xE8, 0x0B, 0, 0, 0, 0xC3];
        code.resize(0x10, 0xCC);
        code.extend([0xFF, 0x25, 0x6A, 0xFF, 0xFF, 0xFF]);
        let mut program = Program::read(code_file(Kind::Bits64, &code)).unwrap();

        assert_eq!(program.name_of(0x1080).as_deref(), Some("Open"));
        assert_eq!(program.name_of(0x1088).as_deref(), Some("test.dll#7"));
        assert_eq!(program.name_of(0x1100).as_deref(), Some("start"));
        assert_eq!(program.name_of(0x1110).as_deref(), Some("Open"));
        assert_eq!(program.name_of(0x1101), None);

        // The import is used where the function in between is called.
        let uses: Vec<u32> = program.uses_of(0x1080).map(|r| r.from).collect();
        assert_eq!(uses, [0x1100]);
        let uses: Vec<u32> = program.uses_of(0x1110).map(|r| r.from).collect();
        assert_eq!(uses, [0x1100]);

        program.set_name(0x1100, Some("first".to_string()));
        assert_eq!(program.name_of(0x1100).as_deref(), Some("first"));
        program.set_name(0x1100, None);
        assert_eq!(program.name_of(0x1100).as_deref(), Some("start"));
    }

    #[test]
    fn letters_in_the_code_are_no_texts() {
        // Five times `push rax`, which is the letter P, and then a text that nothing runs.
        let program = Program::read(code_file(Kind::Bits64, b"PPPPP\xC3Hello")).unwrap();
        let texts = program.texts.iter();
        let texts: Vec<_> = texts.map(|text| text.read(&program.bytes, 100)).collect();
        assert!(texts.contains(&"Hello".to_string()));
        assert!(!texts.iter().any(|text| text.starts_with('P')));
    }

    #[test]
    fn damaged_lists_are_reported_and_the_rest_is_shown() {
        let mut bytes = small_file(Kind::Bits64);
        bytes[0x20E] = 0xFF;
        let program = Program::read(bytes).unwrap();
        assert_eq!(program.problems.len(), 1);
        assert_eq!(program.sections.len(), 1);
    }

    #[test]
    fn damaged_files_never_crash() {
        let good = code_file(Kind::Bits64, &[0xE8, 0, 0, 0, 0, 0xC3]);
        for place in 0..good.len() {
            for value in [0x00, 0x01, 0x7F, 0x80, 0xFF] {
                let mut bytes = good.clone();
                bytes[place] = value;
                if let Ok(program) = Program::read(bytes) {
                    let _ = crate::analysis::find_signs(&program);
                    for function in &program.code.functions {
                        let _ = crate::analysis::list_function(&program, *function);
                    }
                }
            }
            let _ = Program::read(good[..place].to_vec());
        }
    }

    #[test]
    fn imports_of_linux_programs_are_used_by_their_callers() {
        for kind in [Kind::Bits32, Kind::Bits64] {
            // call the small function for `Open`; ret
            let bytes = small_elf(kind, &[0xE8, 0xFB, 3, 0, 0, 0xC3]);
            let program = Program::read(bytes).unwrap();
            let uses: Vec<u32> = program.uses_of(0x1800).map(|r| r.from).collect();
            assert_eq!(uses, [0x1000]);
        }
    }

    #[test]
    fn lists_of_numbers_have_only_long_texts() {
        let mut bytes = small_elf(Kind::Bits64, &[0xC3]);
        // Behind the end of the list for the loader.
        put(&mut bytes, 0x1AC0, b"Short");
        put(&mut bytes, 0x1AD0, b"A hidden text");
        let program = Program::read(bytes).unwrap();
        let texts = program.texts.iter();
        let texts: Vec<_> = texts.map(|t| t.read(&program.bytes, 100)).collect();
        assert!(!texts.contains(&"Short".to_string()), "{texts:?}");
        assert!(texts.contains(&"A hidden text".to_string()), "{texts:?}");
        // The names are texts as before.
        assert!(texts.contains(&"libtest.so.1".to_string()), "{texts:?}");
    }
}
