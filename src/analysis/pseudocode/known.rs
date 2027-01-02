//! Structures that the user gave names to, and where else in the program they are used.
//!
//! In one function, a structure is called by something that holds its address: a variable, a place
//! on the stack, a place in the data, or the result of the function. When it gets a name, the calls
//! are followed from there. First to those who give the address to this function, because they give
//! the same structure. Then from all of these to the functions that they give it to. A function
//! that is found like that says nothing about its other callers: it could take any address, such
//! as one that frees memory.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::types::{Piece, Seen};
use super::{as_name, look_at, write_shown};
use crate::analysis::{Function, Program, ReferenceKind};

/// So many functions are read for one name.
const MOST_FUNCTIONS: usize = 300;
/// Longer functions take too long for that.
const LONGEST_FUNCTION: u32 = 20_000;
/// Stands for "not one of these", as the user said.
const NONE: u32 = 0;
/// The result of a function, as something that holds an address.
pub const RESULT: &str = "result";

/// What the user and the calls said about structures.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Known {
    /// Each one by its number, from 1 on.
    pub structures: BTreeMap<u32, KnownStructure>,
    /// For each function by its start: what holds the address of which structure. With 0 it is
    /// none, and nothing else may say so.
    pub places: BTreeMap<u32, BTreeMap<String, u32>>,
    /// The places in the data that hold an address of one.
    pub globals: BTreeMap<u32, u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KnownStructure {
    /// Empty if only its fields have names.
    pub name: String,
    pub fields: BTreeMap<u32, KnownField>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KnownField {
    pub name: String,
    pub size: u8,
    pub is_decimal: bool,
    /// The structure whose address stands there.
    pub leads: Option<u32>,
}

impl Known {
    /// Gives a name to what a `RustMark` stands for, in all functions. An empty one takes it away. Returns whether
    /// there is such a thing in the function.
    pub fn rename(&mut self, program: &Program, function: Function, id: &str, name: &str) -> bool {
        let seen = write_shown(program, function, &HashMap::new(), self).seen;
        let mut look = Look::new(program);
        let done = if let Some(id) = id.strip_prefix("struct ") {
            self.rename_structure(&mut look, function, &seen, id, name)
        } else if let Some((id, offset)) =
            id.strip_prefix("field ").and_then(|id| id.split_once(' '))
        {
            let offset = u32::from_str_radix(offset, 16).ok();
            offset.and_then(|offset| {
                let is_known = seen.iter().any(|seen| {
                    let number = seen.number.and_then(|number| self.structures.get(&number));
                    seen.id == id
                        && (seen.pieces.iter().any(|piece| piece.offset == offset)
                            || number.is_some_and(|known| known.fields.contains_key(&offset)))
                });
                if !is_known || name.is_empty() && number_of(&seen, id).is_none() {
                    return None;
                }
                let number = self.ensure(&mut look, function, &seen, id)?;
                let field = self.structures.get_mut(&number)?.fields.entry(offset);
                field.or_default().name = name.to_string();
                Some(())
            })
        } else {
            None
        };
        self.clean();
        done.is_some()
    }

    /// Says that an address in a function does not belong to the structure that it is shown with.
    /// For other functions nothing changes. `id`: as for `rename`.
    pub fn take_out(&mut self, program: &Program, function: Function, id: &str) -> bool {
        let seen = write_shown(program, function, &HashMap::new(), self).seen;
        let id = id.strip_prefix("struct ");
        let this = id.and_then(|id| seen.iter().find(|seen| seen.id == id));
        let Some(this) = this.filter(|this| this.number.is_some()) else {
            return false;
        };
        self.forget(function.start, this);
        match this.id.rsplit_once('.') {
            Some((parent, offset)) => {
                if let Some(field) = self.field_of(&seen, parent, offset) {
                    field.leads = None;
                }
            }
            None => self.place(function.start, &this.id, NONE),
        }
        self.clean();
        true
    }

    fn rename_structure(
        &mut self,
        look: &mut Look,
        function: Function,
        seen: &[Seen],
        id: &str,
        name: &str,
    ) -> Option<()> {
        let this = seen.iter().find(|seen| seen.id == id)?;
        if name.is_empty() {
            self.structures.get_mut(&this.number?)?.name.clear();
            return Some(());
        }
        let word = as_name(name);
        let mut same = self.structures.iter();
        let same = same.find(|(_, known)| !known.name.is_empty() && as_name(&known.name) == word);
        match same.map(|(&number, _)| number) {
            // It is one that has this name already.
            Some(number) if this.number != Some(number) => {
                self.forget(function.start, this);
                self.link(look, function, seen, id, number)
            }
            Some(_) => Some(()),
            None => {
                let number = self.ensure(look, function, seen, id)?;
                self.structures.get_mut(&number)?.name = name.to_string();
                Some(())
            }
        }
    }

    /// The number of a structure in a function. One without a number gets one.
    fn ensure(
        &mut self,
        look: &mut Look,
        function: Function,
        seen: &[Seen],
        id: &str,
    ) -> Option<u32> {
        let this = seen.iter().find(|seen| seen.id == id)?;
        if let Some(number) = this.number {
            return Some(number);
        }
        let number = self
            .structures
            .keys()
            .next_back()
            .map_or(1, |last| last + 1);
        self.structures.insert(number, KnownStructure::default());
        self.forget(function.start, this);
        self.link(look, function, seen, id, number)?;
        Some(number)
    }

    fn link(
        &mut self,
        look: &mut Look,
        function: Function,
        seen: &[Seen],
        id: &str,
        number: u32,
    ) -> Option<()> {
        let this = seen.iter().find(|seen| seen.id == id)?;
        self.learn(number, &this.pieces);
        let Some((parent, offset)) = id.rsplit_once('.') else {
            self.place(function.start, id, number);
            self.spread(look, function, id, number);
            return Some(());
        };
        let around = self.ensure(look, function, seen, parent)?;
        let offset = u32::from_str_radix(offset, 16).ok()?;
        let fields = &mut self.structures.get_mut(&around)?.fields;
        fields.entry(offset).or_default().leads = Some(number);
        Some(())
    }

    fn field_of(&mut self, seen: &[Seen], id: &str, offset: &str) -> Option<&mut KnownField> {
        let number = number_of(seen, id)?;
        let offset = u32::from_str_radix(offset, 16).ok()?;
        self.structures.get_mut(&number)?.fields.get_mut(&offset)
    }

    fn place(&mut self, function: u32, id: &str, number: u32) {
        let places = self.places.entry(function).or_default();
        places.insert(id.to_string(), number);
    }

    fn forget(&mut self, function: u32, seen: &Seen) {
        if let Some(places) = self.places.get_mut(&function) {
            places.retain(|id, _| !seen.holders.contains(id));
        }
    }

    /// The structure whose address one of these holds. `Some(None)`: certainly none.
    pub(super) fn held_by(&self, function: u32, holders: &[String]) -> Option<Option<u32>> {
        let places = self.places.get(&function);
        let mut found = holders.iter().filter_map(|id| places?.get(id).copied());
        if let Some(first) = found.next() {
            let is_none = first == NONE || found.any(|number| number == NONE);
            return Some((!is_none).then_some(first));
        }
        let mut globals = holders.iter().filter_map(|id| global(id));
        globals.find_map(|place| self.globals.get(&place).map(|&number| Some(number)))
    }

    /// Adds the fields that are new. What is known stays.
    fn learn(&mut self, number: u32, pieces: &[Piece]) {
        let Some(known) = self.structures.get_mut(&number) else {
            return;
        };
        for piece in pieces {
            let is_free = known.is_free(piece.offset, piece.size);
            match known.fields.get_mut(&piece.offset) {
                Some(field) if field.size == 0 => {
                    (field.size, field.is_decimal) = (piece.size, piece.is_decimal);
                }
                Some(field) => field.is_decimal |= field.size == piece.size && piece.is_decimal,
                None if is_free => {
                    let (size, is_decimal) = (piece.size, piece.is_decimal);
                    let field = KnownField {
                        size,
                        is_decimal,
                        ..KnownField::default()
                    };
                    known.fields.insert(piece.offset, field);
                }
                None => {}
            }
        }
    }

    /// Follows the calls from a function, and notes who else uses the structure.
    fn spread(&mut self, look: &mut Look, function: Function, id: &str, number: u32) {
        let mut open = VecDeque::from([(function, id.to_string(), true)]);
        let mut done: HashSet<(u32, String)> = HashSet::new();
        let mut is_first = true;
        while let Some((function, id, goes_up)) = open.pop_front() {
            let Some(seen) = look.at(function) else {
                continue;
            };
            let Some(this) = seen.iter().find(|seen| seen.holders.contains(&id)) else {
                continue;
            };
            if !done.insert((function.start, this.id.clone())) {
                continue;
            }
            if !is_first {
                // A function that only passes on what it gets could take anything.
                let fits = !this.is_other && self.fits(number, &this.pieces);
                let held = self.held_by(function.start, &this.holders);
                let is_taken = held.is_some_and(|held| held != Some(number));
                if !fits || is_taken || !goes_up && !this.is_structure {
                    continue;
                }
                if held.is_none() {
                    self.place(function.start, &this.id, number);
                }
                self.learn(number, &this.pieces);
            }
            is_first = false;
            let this = this.clone();
            if goes_up {
                for holder in &this.holders {
                    if let Some(place) = global(holder) {
                        self.globals.entry(place).or_insert(number);
                        for user in look.users_of(place, ReferenceKind::Data) {
                            open.push_back((user, holder.clone(), true));
                        }
                    }
                    let is_outside = holder == RESULT
                        || holder.ends_with("@start")
                        || holder.starts_with("arg_");
                    if !is_outside {
                        continue;
                    }
                    for caller in look.users_of(function.start, ReferenceKind::Call) {
                        let Some(seen) = look.at(caller) else { break };
                        for seen in seen {
                            let gives =
                                |(to, id): &(u32, String)| *to == function.start && id == holder;
                            if seen.outside.iter().any(gives) {
                                open.push_back((caller, seen.id.clone(), true));
                            }
                        }
                    }
                }
            }
            for (to, id) in this.outside {
                let called = look.program.code.function_at(to);
                let is_own = !look.program.is_library_function(to);
                if let Some(called) = called.filter(|called| called.start == to && is_own) {
                    open.push_back((called, id, false));
                }
            }
        }
    }

    /// Whether the fields can belong to the structure: none of them starts inside of another one
    /// and ends behind it.
    fn fits(&self, number: u32, pieces: &[Piece]) -> bool {
        let Some(known) = self.structures.get(&number) else {
            return false;
        };
        pieces.iter().all(|piece| {
            let (start, end) = (piece.offset, piece.offset.saturating_add(piece.size.into()));
            known
                .fields
                .range(..end)
                .rev()
                .take(16)
                .all(|(&other, field)| {
                    let other_end = other.saturating_add(field.size.into());
                    other_end <= start
                        || other <= start && end <= other_end
                        || start <= other && other_end <= end
                })
        })
    }

    /// Takes away what has no name and what nothing uses any more.
    fn clean(&mut self) {
        loop {
            let mut used: BTreeSet<u32> = self.globals.values().copied().collect();
            used.extend(self.places.values().flat_map(BTreeMap::values));
            let fields = |known: &KnownStructure| {
                let fields = known.fields.values();
                fields.filter_map(|field| field.leads).collect::<Vec<_>>()
            };
            used.extend(self.structures.values().flat_map(fields));
            let has_name = |known: &KnownStructure| {
                let mut fields = known.fields.values();
                !known.name.is_empty()
                    || fields.any(|field| !field.name.is_empty() || field.leads.is_some())
            };
            let count = self.structures.len();
            self.structures
                .retain(|number, known| used.contains(number) && has_name(known));
            let all: BTreeSet<u32> = self.structures.keys().copied().collect();
            self.globals.retain(|_, number| all.contains(number));
            for places in self.places.values_mut() {
                places.retain(|_, number| *number == NONE || all.contains(number));
            }
            self.places.retain(|_, places| !places.is_empty());
            for known in self.structures.values_mut() {
                for field in known.fields.values_mut() {
                    field.leads = field.leads.filter(|number| all.contains(number));
                }
            }
            if self.structures.is_empty() {
                self.places.clear();
            }
            if self.structures.len() == count {
                return;
            }
        }
    }

    /// Adds what others know, where nothing is known yet. Returns how many names are new, and how
    /// many stayed as they were.
    pub fn add(&mut self, other: Known) -> (usize, usize) {
        let (mut added, mut kept) = (0, 0);
        let mut next = self
            .structures
            .keys()
            .next_back()
            .map_or(1, |last| last + 1);
        // The same structure can have another number here.
        let mut numbers: HashMap<u32, u32> = HashMap::from([(NONE, NONE)]);
        for (&number, theirs) in &other.structures {
            let same = self.structures.iter().find(|(_, mine)| {
                !theirs.name.is_empty() && as_name(&mine.name) == as_name(&theirs.name)
            });
            // Or the same thing has another name here.
            let held = other.places.iter().find_map(|(function, places)| {
                let mine = self.places.get(function)?;
                let mut places = places.iter().filter(|place| *place.1 == number);
                places.find_map(|(id, _)| mine.get(id).filter(|&&mine| mine != NONE))
            });
            let mine = same.map(|(&mine, _)| mine).or(held.copied());
            numbers.insert(
                number,
                mine.unwrap_or_else(|| {
                    next += 1;
                    next - 1
                }),
            );
        }
        for (number, theirs) in other.structures {
            let mine = self.structures.entry(numbers[&number]).or_default();
            let mut offer = |mine: &mut String, theirs: String| {
                if theirs.is_empty() {
                    return;
                }
                if mine.is_empty() {
                    mine.clone_from(&theirs);
                }
                match *mine == theirs {
                    true => added += 1,
                    false => kept += 1,
                }
            };
            offer(&mut mine.name, theirs.name);
            for (offset, field) in theirs.fields {
                let leads = field.leads.and_then(|number| numbers.get(&number).copied());
                // A name is kept, also if it is for a part of another field.
                let is_free = mine.is_free(offset, field.size) || !field.name.is_empty();
                if !mine.fields.contains_key(&offset) && !is_free {
                    continue;
                }
                let known = mine.fields.entry(offset).or_default();
                if known.size == 0 {
                    (known.size, known.is_decimal) = (field.size, field.is_decimal);
                }
                known.leads = known.leads.or(leads);
                offer(&mut known.name, field.name);
            }
        }
        for (function, places) in other.places {
            let mine = self.places.entry(function).or_default();
            for (id, number) in places {
                if let Some(&number) = numbers.get(&number) {
                    mine.entry(id).or_insert(number);
                }
            }
        }
        for (place, number) in other.globals {
            if let Some(&number) = numbers.get(&number) {
                self.globals.entry(place).or_insert(number);
            }
        }
        self.clean();
        (added, kept)
    }

    /// How many names there are.
    pub fn count(&self) -> usize {
        let fields = |known: &KnownStructure| {
            let named = known.fields.values().filter(|field| !field.name.is_empty());
            named.count() + usize::from(!known.name.is_empty())
        };
        self.structures.values().map(fields).sum()
    }
}

impl KnownStructure {
    /// Whether nothing stands at these bytes yet.
    pub(super) fn is_free(&self, offset: u32, size: u8) -> bool {
        let end = offset.saturating_add(size.into());
        let before = self.fields.range(..end).next_back();
        before.is_none_or(|(&other, field)| {
            other.saturating_add(field.size.into()) <= offset && other != offset
        })
    }
}

fn number_of(seen: &[Seen], id: &str) -> Option<u32> {
    seen.iter().find(|seen| seen.id == id)?.number
}

/// The place in the data, if it holds the address.
fn global(holder: &str) -> Option<u32> {
    u32::from_str_radix(holder.strip_prefix('@')?, 16).ok()
}

/// What other functions do with addresses. Each one is only read once.
struct Look<'a> {
    program: &'a Program,
    seen: HashMap<u32, Vec<Seen>>,
}

impl<'a> Look<'a> {
    fn new(program: &'a Program) -> Self {
        let seen = HashMap::new();
        Look { program, seen }
    }

    /// Nothing if it is too long, or if enough were read.
    fn at(&mut self, function: Function) -> Option<&Vec<Seen>> {
        let Function { start, end, .. } = function;
        if !self.seen.contains_key(&start) {
            if end - start > LONGEST_FUNCTION || self.seen.len() >= MOST_FUNCTIONS {
                return None;
            }
            let seen = look_at(self.program, function);
            self.seen.insert(start, seen);
        }
        self.seen.get(&start)
    }

    /// The functions that call a function or use a place in the data, each one once.
    fn users_of(&self, address: u32, kind: ReferenceKind) -> Vec<Function> {
        let references = self.program.code.references_to(address).iter();
        let references = references.filter(|reference| reference.kind == kind);
        let mut starts = BTreeSet::new();
        references
            .filter_map(|reference| self.program.code.function_at(reference.from))
            .filter(|function| starts.insert(function.start))
            .take(MOST_FUNCTIONS)
            .collect()
    }
}
