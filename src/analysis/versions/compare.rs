//! Compares two versions of a program: which function became which, and what is new or gone.
//!
//! Functions have no names in most files, and another version has all of them at other addresses.
//! So pairs are found step by step, the certain ones first: the same name, the same code, the same
//! text that no other function uses, and then functions that are called by a pair, or stand
//! between two pairs, and are alike enough.
//!
//! Takes O(n log n) steps for n instructions. Comparing functions that are only alike has a limit.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};

use iced_x86::{Decoder, DecoderOptions, FlowControl};

use super::difference::align;
use crate::analysis::code::arm;
use crate::analysis::code::listing::instruction_at;
use crate::analysis::{Function, Program, Reference, ReferenceKind};
use crate::pe::{Function as Import, Kind};

/// Functions that are called by a pair, or stand between two, must be alike by this much percent.
const ENOUGH_FOR_CALLED: u8 = 50;
const ENOUGH_FOR_NEIGHBOURS: u8 = 60;
/// Shorter functions look the same by chance, so the same code alone is not enough.
const FEWEST_INSTRUCTIONS: usize = 6;
/// So many functions at once are compared with each other, and so many steps are taken for it.
const MOST_COMBINATIONS: usize = 4096;
const MOST_APART: usize = 32;
const MOST_STEPS: usize = 400_000_000;
const MOST_ROUNDS: usize = 12;
const LONGEST_TEXT: usize = 400;

/// A function in both versions. The addresses are where it starts.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Pair {
    pub old: u32,
    pub new: u32,
    /// In percent. 100 means that the code does the same with the same things.
    pub likeness: u8,
    /// The code is the same, but it may use other functions, texts or numbers.
    pub is_same_code: bool,
}

/// What is only in one of the two versions, sorted.
#[derive(Debug, Default, PartialEq)]
pub struct Only {
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

#[derive(Debug)]
pub struct Comparison {
    /// Sorted by the place in the new version.
    pub pairs: Vec<Pair>,
    /// Functions that only one version has, by their start.
    pub removed: Vec<u32>,
    pub added: Vec<u32>,
    pub imports: Only,
    pub exports: Only,
    pub texts: Only,
    /// The same pairs by the place in the old version.
    by_old: Vec<(u32, u32)>,
    /// Where data of the old version is in the new one. Known from code that is the same.
    pub(super) data: HashMap<u32, u32>,
}

/// What is needed of one version.
struct Side<'a> {
    program: &'a Program,
    bodies: Vec<Body>,
    /// The name of each import, by its address.
    imports: HashMap<u32, String>,
}

/// What a function looks like, without the addresses in it.
struct Body {
    /// Made from the instructions, and from the texts and imports that they use.
    with_names: u64,
    /// Made from the instructions alone.
    code: u64,
    instructions: usize,
    /// Each kind of instruction together with the one before it. Sorted.
    steps: Vec<u32>,
    /// The texts that it uses.
    texts: Vec<u64>,
}

/// Compares two versions of a program. Fails if they are made for different processors.
pub fn compare(old: &Program, new: &Program) -> Result<Comparison, &'static str> {
    if old.header.machine != new.header.machine {
        return Err("The two files are made for different processors.");
    }
    let (old, new) = (Side::new(old), Side::new(new));
    let mut matcher = Matcher {
        to_new: vec![None; old.bodies.len()],
        to_old: vec![None; new.bodies.len()],
        open: Vec::new(),
        steps: Cell::new(0),
        old: &old,
        new: &new,
    };
    matcher.run();
    Ok(matcher.finish())
}

impl<'a> Side<'a> {
    fn new(program: &'a Program) -> Side<'a> {
        let mut imports = HashMap::new();
        for library in &program.imports {
            for (function, slot) in library.places() {
                let name = match function {
                    Import::Name(name) => name.clone(),
                    Import::Number(number) => format!("{}#{number}", library.name),
                };
                imports.insert(slot, name);
            }
        }
        let mut side = Side {
            program,
            bodies: Vec::new(),
            imports,
        };
        let count = program.code.functions.len();
        side.bodies = (0..count).map(|place| side.body(place)).collect();
        side
    }

    fn references(&self, place: usize) -> &'a [Reference] {
        let function = self.program.code.functions[place];
        let code = &self.program.code;
        code.references_from(function.start, function.end)
    }

    /// The place of the function that starts here.
    fn place_of(&self, start: u32) -> Option<usize> {
        let functions = &self.program.code.functions;
        functions.binary_search_by_key(&start, |f| f.start).ok()
    }

    fn body(&self, place: usize) -> Body {
        let mut code = FIRST_HASH;
        let mut kinds = vec![0];
        each_instruction(self.program, place, |_, hash, kind| {
            code = mix(code, hash);
            kinds.push(kind);
        });
        kinds.push(0);
        let mut steps: Vec<u32> = kinds.windows(2).map(|two| two[0] << 16 | two[1]).collect();
        steps.sort_unstable();

        let mut with_names = code;
        let mut texts = Vec::new();
        for reference in self.references(place) {
            if let Some(name) = self.imports.get(&reference.to) {
                with_names = mix(with_names, hash_of(name.as_bytes()));
            } else if let Some(text) = self.text_at(reference.to) {
                let hash = hash_of(text.as_bytes());
                with_names = mix(with_names, hash);
                texts.push(hash);
            }
        }
        texts.sort_unstable();
        texts.dedup();
        Body {
            with_names,
            code,
            instructions: kinds.len() - 2,
            steps,
            texts,
        }
    }

    fn text_at(&self, address: u32) -> Option<String> {
        let text = self.program.text_at(address)?;
        Some(text.read(&self.program.bytes, LONGEST_TEXT))
    }

    /// The functions that a function leads to or uses, each once and in this order.
    fn used_by(&self, place: usize) -> Vec<usize> {
        let mut used = Vec::new();
        let mut known = BTreeSet::new();
        for reference in self.references(place) {
            if let Some(other) = self.place_of(reference.to)
                && known.insert(other)
            {
                used.push(other);
            }
        }
        used
    }

    /// Whether a number could be an address in the program.
    fn is_address(&self, value: u64) -> bool {
        image(self.program).contains(&value)
    }
}

const FIRST_HASH: u64 = 0xCBF2_9CE4_8422_2325;

fn mix(hash: u64, value: u64) -> u64 {
    (hash ^ value).wrapping_mul(0x100_0000_01B3).rotate_left(23)
}

fn hash_of(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(FIRST_HASH, |hash, &byte| mix(hash, byte.into()))
}

/// The addresses of a program in memory.
pub(super) fn image(program: &Program) -> std::ops::Range<u64> {
    let sections = program.sections.iter();
    let ends = sections.map(|section| section.address.saturating_add(section.memory_size));
    let base = program.header.image_base;
    base..base.saturating_add(ends.max().unwrap_or(0).into())
}

/// Calls `tell` with the address of each instruction of a function, a number made from its bytes
/// without the addresses in them, and a number of 16 bits for the kind of instruction. Data between
/// them is left out.
fn each_instruction(program: &Program, place: usize, mut tell: impl FnMut(u32, u64, u32)) {
    let function = program.code.functions[place];
    if program.has_arm_code() {
        return each_arm_instruction(program, function, tell);
    }
    let Some(position) = program.layout.position_of(function.start) else {
        return;
    };
    let rest = program.bytes.get(position..).unwrap_or(&[]);
    let code = &rest[..rest.len().min((function.end - function.start) as usize)];
    let kind = program.header.kind;
    let image = image(program);
    let references = program.code.references_from(function.start, function.end);
    // The table of a `switch` is found with its distance from the start of the program.
    let has_table = references
        .windows(2)
        .any(|two| two[0].from == two[1].from && two.iter().all(|r| r.kind == ReferenceKind::Jump));
    let bits = kind.address_size() as u32 * 8;
    let mut decoder = Decoder::with_ip(bits, code, 0, DecoderOptions::NONE);
    let mut at = 0;
    while at < code.len() {
        let address = function.start + at as u32;
        if !program.code.is_instruction(address) {
            at += 1;
            continue;
        }
        if decoder.position() != at && decoder.set_position(at).is_err() {
            return;
        }
        let instruction = decoder.decode();
        let size = instruction.len();
        if instruction.is_invalid() || size == 0 {
            at += 1;
            continue;
        }
        let constants = decoder.get_constant_offsets(&instruction);
        let is_way = !matches!(
            instruction.flow_control(),
            FlowControl::Next
                | FlowControl::Return
                | FlowControl::Interrupt
                | FlowControl::Exception
        );
        let bytes = &code[at..(at + size).min(code.len())];
        let mut hash = FIRST_HASH;
        let mut left_out = [false; 16];
        for (start, size, is_distance, can_be_table) in [
            (
                constants.displacement_offset(),
                constants.displacement_size(),
                instruction.is_ip_rel_memory_operand(),
                has_table && kind == Kind::Bits64,
            ),
            (
                constants.immediate_offset(),
                constants.immediate_size(),
                is_way,
                false,
            ),
        ] {
            let Some(number) = bytes.get(start..start + size).filter(|n| n.len() >= 4) else {
                continue;
            };
            let value = number
                .iter()
                .rev()
                .fold(0, |all, &byte| all << 8 | u64::from(byte));
            let is_table = can_be_table && (0x1000..image.end - image.start).contains(&value);
            if is_distance || is_table || image.contains(&value) {
                left_out[start..start + size].fill(true);
            }
        }
        for (&byte, is_out) in bytes.iter().zip(left_out) {
            hash = mix(hash, if is_out { 0x100 } else { byte.into() });
        }
        tell(address, hash, instruction.code() as u32);
        at += size;
    }
}

/// The same for ARM, where an instruction only has a part of an address.
fn each_arm_instruction(
    program: &Program,
    function: Function,
    mut tell: impl FnMut(u32, u64, u32),
) {
    let references = program.code.references_from(function.start, function.end);
    let mut leaves = references
        .iter()
        .filter(|reference| !(function.start..function.end).contains(&reference.to))
        .map(|reference| reference.from)
        .peekable();
    let start = function.start.next_multiple_of(arm::SIZE);
    for address in (start..function.end).step_by(arm::SIZE as usize) {
        let Some(word) = arm::word_at(program, address) else {
            continue;
        };
        while leaves.next_if(|&from| from < address).is_some() {}
        let leaves = leaves.peek() == Some(&address);
        let hash = mix(FIRST_HASH, arm::without_address(word, leaves).into());
        tell(address, hash, word >> 21);
    }
}

/// How often both versions must have the same code.
#[derive(Clone, Copy)]
enum Often {
    Once,
    Equally,
    Any,
}

struct Matcher<'a> {
    old: &'a Side<'a>,
    new: &'a Side<'a>,
    /// For each function of one version its place in the other.
    to_new: Vec<Option<usize>>,
    to_old: Vec<Option<usize>>,
    /// Pairs whose calls were not looked at yet.
    open: Vec<(usize, usize)>,
    /// How much was compared until now.
    steps: Cell<usize>,
}

impl Matcher<'_> {
    fn run(&mut self) {
        self.pair_by_name();
        self.pair_by_hash(0, Often::Once, |body| body.with_names);
        self.pair_by_hash(FEWEST_INSTRUCTIONS, Often::Once, |body| body.code);
        self.pair_by_text();
        self.pair_around();
        // The same code several times: now it is clearer which one is which.
        self.pair_by_hash(0, Often::Equally, |body| body.with_names);
        self.pair_by_hash(FEWEST_INSTRUCTIONS, Often::Equally, |body| body.code);
        self.pair_around();
        // More often in one version: which one is new makes no difference.
        self.pair_by_hash(0, Often::Any, |body| body.with_names);
        self.pair_by_hash(FEWEST_INSTRUCTIONS, Often::Any, |body| body.code);
        self.pair_around();
    }

    /// Goes from the pairs to what they use and to their neighbours, until nothing new is found.
    fn pair_around(&mut self) {
        for _ in 0..MOST_ROUNDS {
            while let Some((old, new)) = self.open.pop() {
                self.pair_used(old, new);
            }
            self.pair_neighbours();
            if self.open.is_empty() {
                break;
            }
        }
    }

    fn pair(&mut self, old: usize, new: usize) {
        if self.to_new[old].is_none() && self.to_old[new].is_none() {
            self.to_new[old] = Some(new);
            self.to_old[new] = Some(old);
            self.open.push((old, new));
        }
    }

    fn pair_by_name(&mut self) {
        let (old, new) = (self.old, self.new);
        let named = |side: &Side| -> HashMap<String, usize> {
            let exports = side.program.exports.iter().filter(|e| e.forward.is_none());
            let exports = exports.filter_map(|e| Some((e.name.clone()?, e.address)));
            let header = &side.program.header;
            // No export can be called like this.
            let own = [
                (
                    "\0start",
                    Some(header.start_address).filter(|&start| start != 0),
                ),
                ("\0main", side.program.main),
            ];
            let own = own.into_iter();
            let own = own.filter_map(|(name, address)| Some((name.to_string(), address?)));
            let all = exports.chain(own);
            all.filter_map(|(name, address)| Some((name, side.place_of(address)?)))
                .collect()
        };
        let in_new = named(new);
        let mut pairs: Vec<_> = named(old)
            .into_iter()
            .filter_map(|(name, place)| Some((place, *in_new.get(&name)?)))
            .collect();
        pairs.sort_unstable();
        pairs.iter().for_each(|&(old, new)| self.pair(old, new));
    }

    /// Pairs functions with the same number.
    fn pair_by_hash(&mut self, fewest: usize, often: Often, hash: impl Fn(&Body) -> u64) {
        let group = |bodies: &[Body], paired: &[Option<usize>]| {
            let mut groups: HashMap<u64, Vec<usize>> = HashMap::new();
            for (place, body) in bodies.iter().enumerate() {
                if paired[place].is_none() && body.instructions >= fewest.max(1) {
                    groups.entry(hash(body)).or_default().push(place);
                }
            }
            groups
        };
        let in_new = group(&self.new.bodies, &self.to_old);
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (hash, old) in group(&self.old.bodies, &self.to_new) {
            if let Some(new) = in_new.get(&hash)
                && match often {
                    Often::Once => old.len() == 1 && new.len() == 1,
                    Often::Equally => old.len() == new.len(),
                    Often::Any => true,
                }
            {
                pairs.extend(old.iter().copied().zip(new.iter().copied()));
            }
        }
        pairs.sort_unstable();
        pairs.iter().for_each(|&(old, new)| self.pair(old, new));
    }

    /// Pairs functions that use a text which no other function uses.
    fn pair_by_text(&mut self) {
        let users = |bodies: &[Body]| {
            let mut users: HashMap<u64, Option<usize>> = HashMap::new();
            for (place, body) in bodies.iter().enumerate() {
                for &text in &body.texts {
                    let user = users.entry(text);
                    user.and_modify(|user| *user = None).or_insert(Some(place));
                }
            }
            users
        };
        let in_new = users(&self.new.bodies);
        let mut pairs: Vec<_> = users(&self.old.bodies)
            .into_iter()
            .filter_map(|(text, old)| Some((old?, (*in_new.get(&text)?)?)))
            .collect();
        pairs.sort_unstable();
        pairs.dedup();
        for (old, new) in pairs {
            if self.likeness(old, new) >= ENOUGH_FOR_CALLED {
                self.pair(old, new);
            }
        }
    }

    fn pair_used(&mut self, old: usize, new: usize) {
        let old = self.old.used_by(old).into_iter();
        let new = self.new.used_by(new).into_iter();
        let old = old.filter(|&place| self.to_new[place].is_none()).collect();
        let new = new.filter(|&place| self.to_old[place].is_none()).collect();
        self.pair_most_alike(old, new, ENOUGH_FOR_CALLED);
    }

    /// Looks at the functions without a partner that stand between the same two pairs.
    fn pair_neighbours(&mut self) {
        let mut gaps = Vec::new();
        let mut gap: Vec<usize> = Vec::new();
        let mut before = None;
        for place in 0..=self.to_new.len() {
            let partner = match self.to_new.get(place) {
                Some(None) => {
                    gap.push(place);
                    continue;
                }
                Some(&partner) => partner,
                None => None,
            };
            if !gap.is_empty() {
                gaps.push((std::mem::take(&mut gap), before, partner));
            }
            before = partner;
        }
        for (old, before, after) in gaps {
            // Close to one of the two: others may have moved in between.
            let free = |place: &usize| self.to_old[*place].is_none();
            let first = before.map_or(0, |place| place + 1);
            let mut new: Vec<usize> = (first..self.to_old.len()).take_while(free).collect();
            if let Some(after) = after {
                new.extend((0..after).rev().take_while(free));
                new.sort_unstable();
                new.dedup();
            }
            self.pair_most_alike(old, new, ENOUGH_FOR_NEIGHBOURS);
        }
    }

    fn pair_most_alike(&mut self, old: Vec<usize>, new: Vec<usize>, enough: u8) {
        // Of many, only those are compared that stand about equally far from the start.
        let is_many = old.len().saturating_mul(new.len()) > MOST_COMBINATIONS;
        let count = old.len().max(1);
        let mut found = Vec::new();
        for (row, &old) in old.iter().enumerate() {
            let middle = row * new.len() / count;
            let columns = match is_many {
                true => middle.saturating_sub(MOST_APART)..(middle + MOST_APART).min(new.len()),
                false => 0..new.len(),
            };
            for column in columns {
                let new = new[column];
                let likeness = self.likeness(old, new);
                if likeness >= enough {
                    // Of several with the same code, the one that also uses the same things.
                    let is_other = likeness == 100 && !self.uses_the_same(old, new);
                    let missing = 100 - likeness + u8::from(is_other);
                    found.push((missing, row.abs_diff(column), old, new));
                }
            }
        }
        found.sort_unstable();
        for (_, _, old, new) in found {
            self.pair(old, new);
        }
    }

    /// How much of the code is the same, in percent: 100 only if all of it is.
    fn likeness(&self, old: usize, new: usize) -> u8 {
        let (old, new) = (&self.old.bodies[old], &self.new.bodies[new]);
        if old.code == new.code {
            return 100;
        }
        let (a, b) = (&old.steps, &new.steps);
        let steps = a.len() + b.len();
        // Too different in size to be alike, or too much was compared already.
        if a.len().min(b.len()) * 3 < a.len().max(b.len()) || self.steps.get() > MOST_STEPS {
            return 0;
        }
        self.steps.set(self.steps.get() + steps);
        let (mut i, mut j, mut same) = (0, 0, 0);
        while i < a.len() && j < b.len() {
            match a[i].cmp(&b[j]) {
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
                std::cmp::Ordering::Equal => {
                    same += 1;
                    i += 1;
                    j += 1;
                }
            }
        }
        (same * 200 / steps).min(99) as u8
    }

    /// Whether two functions with the same code also use the same things.
    fn uses_the_same(&self, old: usize, new: usize) -> bool {
        let (a, b) = (self.old.references(old), self.new.references(new));
        let (old, new) = (
            self.old.program.code.functions[old],
            self.new.program.code.functions[new],
        );
        a.len() == b.len()
            && a.iter().zip(b).all(|(a, b)| {
                let is_inside = old.start <= a.to && a.to < old.end;
                let is_at = a.from - old.start == b.from - new.start && a.kind == b.kind;
                is_at
                    && match is_inside {
                        true => a.to - old.start == b.to.wrapping_sub(new.start),
                        false => self.is_same_thing(a, b),
                    }
            })
    }

    fn is_same_thing(&self, a: &Reference, b: &Reference) -> bool {
        let (old, new) = (self.old, self.new);
        match (old.place_of(a.to), new.place_of(b.to)) {
            (Some(a), Some(b)) => {
                return self.to_new[a] == Some(b)
                    || old.bodies[a].with_names == new.bodies[b].with_names;
            }
            (None, None) => {}
            _ => return false,
        }
        let (name, other) = (old.imports.get(&a.to), new.imports.get(&b.to));
        if name.is_some() || other.is_some() {
            return name == other;
        }
        if let (Some(a), Some(b)) = (old.text_at(a.to), new.text_at(b.to)) {
            return a == b;
        }
        // A number that the program only reads, for example the 3.14 of a calculation.
        let constant = |side: &Side<'_>, reference: &Reference| {
            let program = side.program;
            let size = match instruction_at(program, reference.from) {
                Some(instruction) => instruction.memory_size().size() as u32,
                None => arm::bytes_read(arm::word_at(program, reference.from)?)?,
            };
            let constant = program
                .layout
                .constant(&program.bytes, reference.to, size)?;
            Some(constant.to_vec())
        };
        if a.kind != ReferenceKind::Data {
            return true;
        }
        let (Some(first), Some(second)) = (constant(old, a), constant(new, b)) else {
            return true;
        };
        let size = old.program.header.kind.address_size();
        let number = |bytes: &[u8]| {
            let bytes = bytes.iter().rev();
            bytes.fold(0, |all, &byte| all << 8 | u64::from(byte))
        };
        first.len() == second.len()
            && first.chunks(size).zip(second.chunks(size)).all(|(a, b)| {
                // An address is another one in each version.
                a == b || old.is_address(number(a)) && new.is_address(number(b))
            })
    }

    fn finish(self) -> Comparison {
        let (old, new) = (&self.old.program, &self.new.program);
        let (before, after) = (&old.code.functions, &new.code.functions);
        let mut pairs = Vec::new();
        let mut data = HashMap::new();
        for (place, partner) in self.to_old.iter().enumerate() {
            let Some(partner) = *partner else { continue };
            let mut likeness = self.likeness(partner, place);
            if likeness == 100 {
                let references = self.old.references(partner).iter();
                for (a, b) in references.zip(self.new.references(place)) {
                    if self.old.place_of(a.to).is_none() && self.new.place_of(b.to).is_none() {
                        data.entry(a.to).or_insert(b.to);
                    }
                }
                likeness -= u8::from(!self.uses_the_same(partner, place));
            }
            pairs.push(Pair {
                old: before[partner].start,
                new: after[place].start,
                likeness,
                is_same_code: self.old.bodies[partner].code == self.new.bodies[place].code,
            });
        }
        let mut by_old: Vec<_> = pairs.iter().map(|pair| (pair.old, pair.new)).collect();
        by_old.sort_unstable();

        let alone = |paired: &[Option<usize>], functions: &[Function]| {
            let places = functions.iter().zip(paired);
            let alone = places.filter(|(_, partner)| partner.is_none());
            alone.map(|(function, _)| function.start).collect()
        };
        let imports = |program: &Program| {
            let libraries = program.imports.iter();
            let names = libraries.flat_map(|library| {
                let functions = library.functions.iter();
                functions.map(|function| match function {
                    Import::Name(name) => format!("{}: {name}", library.name),
                    Import::Number(number) => format!("{}: #{number}", library.name),
                })
            });
            names.collect()
        };
        let exports = |program: &Program| {
            let exports = program.exports.iter();
            exports.filter_map(|export| export.name.clone()).collect()
        };
        let texts = |program: &Program| {
            let texts = program.texts.iter();
            texts
                .map(|text| text.read(&program.bytes, LONGEST_TEXT))
                .collect()
        };
        Comparison {
            removed: alone(&self.to_new, before),
            added: alone(&self.to_old, after),
            imports: only(imports(old), imports(new)),
            exports: only(exports(old), exports(new)),
            texts: only(texts(old), texts(new)),
            pairs,
            by_old,
            data,
        }
    }
}

fn only(old: BTreeSet<String>, new: BTreeSet<String>) -> Only {
    Only {
        removed: old.difference(&new).cloned().collect(),
        added: new.difference(&old).cloned().collect(),
    }
}

impl Comparison {
    /// The pair whose function starts here in the new version.
    pub fn pair_of_new(&self, start: u32) -> Option<Pair> {
        let place = self.pairs.binary_search_by_key(&start, |pair| pair.new);
        Some(self.pairs[place.ok()?])
    }

    /// The pair whose function starts here in the old version.
    pub fn pair_of_old(&self, start: u32) -> Option<Pair> {
        let place = self.by_old.binary_search_by_key(&start, |pair| pair.0);
        self.pair_of_new(self.by_old[place.ok()?].1)
    }

    /// Where data of the old version is in the new one, if that is known.
    pub(super) fn new_place_of_data(&self, address: u32) -> Option<u32> {
        self.data.get(&address).copied()
    }

    /// Gives the functions of the old version the names that they have in the new one. Then the
    /// same function has the same name in both, and others never have.
    pub fn name_like_new(&self, old: &mut Program, new: &Program) {
        for &start in &self.removed {
            let name = old.name_of(start).unwrap_or_default();
            if name.starts_with("sub_") || name.starts_with("part_") {
                old.set_name(start, Some(format!("old_{name}")));
            }
        }
        for pair in &self.pairs {
            old.set_name(pair.old, new.name_of(pair.new));
        }
        for (&before, &after) in &self.data {
            if let Some(name) = new.name_of(after) {
                old.set_name(before, Some(name));
            }
        }
    }

    /// The same for one place of the new version that got another name. O(n) steps for data.
    pub fn rename_like_new(&self, old: &mut Program, new: &Program, address: u32) {
        let name = new.name_of(address);
        if let Some(pair) = self.pair_of_new(address) {
            old.set_name(pair.old, name);
            return;
        }
        for (&before, _) in self.data.iter().filter(|(_, after)| **after == address) {
            old.set_name(before, name.clone());
        }
    }

    /// Finds the same places in the new version, for example to move comments there. In a function
    /// that was changed, only instructions that are still there have a place.
    pub fn find_places(
        &self,
        old: &Program,
        new: &Program,
        addresses: impl IntoIterator<Item = u32>,
    ) -> HashMap<u32, u32> {
        // Each function is only looked at once.
        let mut moved: HashMap<u32, HashMap<u32, u32>> = HashMap::new();
        let mut places = HashMap::new();
        for address in addresses {
            let Some(function) = old.code.function_at(address) else {
                places.extend(self.new_place_of_data(address).map(|new| (address, new)));
                continue;
            };
            let Some(pair) = self.pair_of_old(function.start) else {
                continue;
            };
            if address == pair.old {
                places.insert(address, pair.new);
                continue;
            }
            let moved = moved.entry(pair.old);
            let moved = moved.or_insert_with(|| same_instructions(old, new, pair));
            places.extend(moved.get(&address).map(|&new| (address, new)));
        }
        places
    }
}

/// The instructions that a function has in both versions.
fn same_instructions(old: &Program, new: &Program, pair: Pair) -> HashMap<u32, u32> {
    let read = |program: &Program, start: u32| {
        let functions = &program.code.functions;
        let (mut addresses, mut hashes) = (Vec::new(), Vec::new());
        if let Ok(place) = functions.binary_search_by_key(&start, |f| f.start) {
            each_instruction(program, place, |address, hash, _| {
                addresses.push(address);
                hashes.push(hash);
            });
        }
        (addresses, hashes)
    };
    let (old, before) = read(old, pair.old);
    let (new, after) = read(new, pair.new);
    let same = align(&before, &after).into_iter();
    same.map(|(a, b)| (old[a], new[b])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::code::testing::{arm_file, code_file};
    use crate::analysis::{Change, show_difference};

    /// A program whose start calls each of these functions. They stand at 0x1130, 0x1150, ...
    fn program(functions: &[&[u8]]) -> Program {
        let mut code = Vec::new();
        for place in 0..functions.len() {
            let to = 0x30 + place * 0x20;
            code.push(0xE8);
            code.extend((to as u32 - (place as u32 + 1) * 5).to_le_bytes());
        }
        code.push(0xC3);
        for (place, function) in functions.iter().enumerate() {
            code.resize(0x30 + place * 0x20, 0xCC);
            code.extend(*function);
        }
        Program::read(code_file(Kind::Bits64, &code)).unwrap()
    }

    /// mov eax, ecx; imul eax, edx; add eax, <number>; xor eax, edx; sub eax, ecx; ret
    fn calculate(number: u8) -> Vec<u8> {
        vec![
            0x8B, 0xC1, 0x0F, 0xAF, 0xC2, 0x83, 0xC0, number, 0x33, 0xC2, 0x2B, 0xC1, 0xC3,
        ]
    }

    /// mov rax, [rcx]; mov [rdx], rax; mov rax, [rcx+8]; mov [rdx+8], rax; mov eax, 1; ret
    const COPY: &[u8] = &[
        0x48, 0x8B, 0x01, 0x48, 0x89, 0x02, 0x48, 0x8B, 0x41, 8, 0x48, 0x89, 0x42, 8, 0xB8, 1, 0,
        0, 0, 0xC3,
    ];
    /// shl rcx, 3; lea rax, [rcx+rcx*2]; not rax; neg rax; bswap rax; ret
    const NEW: &[u8] = &[
        0x48, 0xC1, 0xE1, 3, 0x48, 0x8D, 0x04, 0x49, 0x48, 0xF7, 0xD0, 0x48, 0xF7, 0xD8, 0x48,
        0x0F, 0xC8, 0xC3,
    ];

    #[test]
    fn finds_what_is_the_same_changed_new_and_gone() {
        let old = program(&[&calculate(5), COPY]);
        let new = program(&[NEW, COPY, &calculate(6)]);
        let found = compare(&old, &new).unwrap();

        assert_eq!(found.added, [0x1130]);
        assert!(found.removed.is_empty());
        let copied = found.pair_of_old(0x1150).unwrap();
        assert_eq!((copied.new, copied.likeness), (0x1150, 100));
        let changed = found.pair_of_new(0x1170).unwrap();
        assert_eq!(changed.old, 0x1130);
        assert!((90..100).contains(&changed.likeness));

        let back = compare(&new, &old).unwrap();
        assert_eq!(back.removed, [0x1130]);
        assert!(back.added.is_empty());
        let itself = compare(&new, &new).unwrap();
        assert!(
            itself
                .pairs
                .iter()
                .all(|p| p.old == p.new && p.likeness == 100)
        );
    }

    #[test]
    fn only_changed_lines_are_different() {
        let mut old = program(&[&calculate(5), COPY]);
        let new = program(&[NEW, COPY, &calculate(6)]);
        let found = compare(&old, &new).unwrap();
        found.name_like_new(&mut old, &new);
        let none = HashMap::new();
        let different = |start| {
            let pair = found.pair_of_new(start).unwrap();
            let lines = show_difference(&found, &old, &new, pair, [&none, &none]);
            assert!(lines.iter().any(|line| line.change == Change::Same));
            let lines = lines.into_iter().filter(|l| l.change != Change::Same);
            lines.map(|l| (l.change, l.text)).collect::<Vec<_>>()
        };
        // The same function at another address.
        assert!(different(0x1150).is_empty());
        let lines = different(0x1170);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].0 == Change::Removed && lines[0].1.contains('5'));
        assert!(lines[1].0 == Change::Added && lines[1].1.contains('6'));
    }

    /// The start calls the same functions in another order. Its code without addresses is the same.
    #[test]
    fn a_call_of_another_function_is_a_change() {
        let mut old = program(&[&calculate(5), COPY]);
        let new = program(&[COPY, &calculate(5)]);
        let found = compare(&old, &new).unwrap();
        let start = found.pair_of_new(0x1100).unwrap();
        assert_eq!(start.likeness, 99);
        found.name_like_new(&mut old, &new);
        let none = HashMap::new();
        let lines = show_difference(&found, &old, &new, start, [&none, &none]);
        assert!(lines.iter().any(|line| line.change == Change::Added));
    }

    #[test]
    fn comments_find_their_place_in_the_new_version() {
        let old = program(&[&calculate(5), COPY]);
        let new = program(&[NEW, COPY, &calculate(6)]);
        let found = compare(&old, &new).unwrap();
        // The start, `xor` in the changed function, its `add` that is another one now, and
        // the middle of an instruction.
        let places = found.find_places(&old, &new, [0x1130, 0x1138, 0x1135, 0x1139]);
        let wanted = HashMap::from([(0x1130, 0x1170), (0x1138, 0x1178)]);
        assert_eq!(places, wanted);
    }

    #[test]
    fn versions_for_other_processors_are_refused() {
        let old = Program::read(code_file(Kind::Bits32, &[0xC3])).unwrap();
        let new = Program::read(code_file(Kind::Bits64, &[0xC3])).unwrap();
        assert!(compare(&old, &new).is_err());
    }

    /// Two small functions behind the start. `first` stands before them.
    fn arm_program(first: &[u32], number: u32) -> Program {
        let long = 6 + first.len() as u32;
        let mut code = vec![
            0x9400_0000 | (4 + first.len() as u32), // bl to the one that changes
            0x9400_0000 | (long + 3),               // bl to the other one
            0xD65F_03C0,                            // ret
            0xD503_201F,                            // nop
        ];
        code.extend(first);
        code.extend([
            0x1B01_7C08,                // mul w8, w0, w1
            0x1100_0108 | number << 10, // add w8, w8, number
            0x4A01_0108,                // eor w8, w8, w1
            0x4B00_0100,                // sub w0, w8, w0
            0xD65F_03C0,                // ret
            0xD503_201F,                // nop
            0xF940_0008,                // ldr x8, [x0]
            0xF900_0028,                // str x8, [x1]
            0x9000_0000,                // adrp x0, the page of this program
            0x9107_C000,                // add x0, x0, 0x1F0
            0xF940_0408,                // ldr x8, [x0, 8]
            0xF900_0428,                // str x8, [x1, 8]
            0xD65F_03C0,                // ret
        ]);
        Program::read(arm_file(&code)).unwrap()
    }

    #[test]
    fn versions_for_arm_are_compared() {
        let old = arm_program(&[], 5);
        let new = arm_program(&[0xD503_201F; 4], 6);
        let found = compare(&old, &new).unwrap();
        assert!(found.added.is_empty() && found.removed.is_empty());
        let changed = found.pair_of_old(0x1110).unwrap();
        assert_eq!(changed.new, 0x1120);
        assert!((50..100).contains(&changed.likeness), "{changed:?}");
        let same = found.pair_of_old(0x1128).unwrap();
        assert_eq!((same.new, same.likeness), (0x1138, 100));
    }
}
