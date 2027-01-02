//! Finds structures and lists: variables that hold an address, and what is used behind it.
//!
//! Each variable, each place on the stack and each field has a node. Nodes that get the same value
//! are joined, and so are the fields at the same place behind them. A list such as
//! `next = next.field_0` leads back to its own structure that way. What speaks against a type
//! takes it away: then the lines stay as they are, with `read` and `write`. The types are only
//! another way to write the same addresses, so a wrong guess does not change what the code does.
//!
//! O(n log n) steps: each join takes one node away.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::as_name;
use super::flow::{Flow, values_in};
use super::known::{Known, RESULT};
use super::lift::{Action, Target};
use super::value::*;
use super::variables::{QUESTION, Variables};
use super::write::{is_decimal, slot_id};

/// Behind this it is more likely something else.
const LONGEST_STRUCTURE: i64 = 0x10_0000;
/// Words that would mean something else as the name of a structure or a field.
const TAKEN: [&str; 36] = [
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "while",
];

type Key = (usize, usize);

/// What stands at one distance from an address.
#[derive(Debug, Clone, Default)]
struct Use {
    /// The sizes that are read or written, one bit for each.
    sizes: u64,
    /// Those of them that are used as decimal numbers.
    decimals: u64,
    /// The node of what stands there, if it can be an address.
    inner: Option<usize>,
}

#[derive(Debug, Default)]
struct Node {
    above: Option<usize>,
    uses: BTreeMap<i64, Use>,
    /// What is used at a distance that is calculated from a number: a list.
    items: Use,
    /// The address moves on by these distances, and the shortest one of them counts.
    step: Option<u64>,
    /// It is changed in a way that fits no structure.
    is_mixed: bool,
    /// How many nodes were joined with it.
    members: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// With a sign behind it that says to which structure it belongs.
    pub name: String,
    pub offset: i64,
    pub size: u8,
    pub is_decimal: bool,
    inner: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// The number of a structure, and its fields.
    Structure(usize, Vec<Field>),
    List(Field),
}

/// A place in memory that belongs to a structure or a list.
pub struct Spot<'a> {
    /// The address of the whole.
    pub base: &'a Value,
    pub field: Field,
    pub what: What<'a>,
}

pub enum What<'a> {
    Field,
    /// Which one in a list.
    Item {
        index: Option<&'a Value>,
        more: i64,
    },
}

/// The parts of an address.
struct Parts<'a> {
    base: &'a Value,
    node: usize,
    index: Option<&'a Value>,
    offset: i64,
}

/// Where the function is, and what is known about its structures.
pub struct Origin<'a> {
    pub known: &'a Known,
    pub function: u32,
    pub is_part: bool,
    /// The full address of the place 0.
    pub base: u64,
}

/// Something that is used behind an address.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub offset: u32,
    pub size: u8,
    pub is_decimal: bool,
}

/// An address in a function, and what is known about it.
#[derive(Debug, Clone)]
pub struct Seen {
    /// Stays the same when the file is opened again.
    pub id: String,
    /// All that holds it: variables, places on the stack and in the data, the result.
    pub holders: Vec<String>,
    /// Its number in `Known`.
    pub number: Option<u32>,
    pub pieces: Vec<Piece>,
    pub is_structure: bool,
    /// It is a list, or used in a way that fits no structure.
    pub is_other: bool,
    /// The functions that it is given to or comes from, and what holds it there.
    pub outside: Vec<(u32, String)>,
}

#[derive(Default)]
pub struct Types {
    /// How many bytes an address has.
    word: u8,
    nodes: Vec<Node>,
    variables: HashMap<u32, usize>,
    slots: HashMap<i64, usize>,
    /// The places in the data by their full address.
    globals: HashMap<u64, usize>,
    /// What the function gives back.
    results: Vec<usize>,
    /// What each address is called, by its node.
    ids: BTreeMap<usize, String>,
    holders: HashMap<usize, Vec<String>>,
    /// The structures that the user gave names to, by their nodes.
    numbers: HashMap<usize, u32>,
    /// The places on the stack that are used as decimal numbers.
    decimal_slots: HashSet<i64>,
    /// How many bytes are used of the variables for large values.
    decimals: HashMap<u32, u8>,
    kinds: HashMap<usize, Kind>,
    /// The nodes of the structures, in the order of their names.
    structures: Vec<usize>,
    names: Vec<String>,
    /// The fields that are only used in other functions.
    others: Vec<Vec<Field>>,
}

fn bit(size: u8) -> u64 {
    1 << (size.min(63))
}

fn largest(sizes: u64) -> u8 {
    63_u32.saturating_sub(sizes.leading_zeros()) as u8
}

impl Types {
    pub fn find(flow: &Flow, variables: &Variables, word: u8, origin: &Origin) -> Types {
        let mut types = Types {
            word,
            ..Types::default()
        };
        // First everything whose meaning is clear. Of two added variables, the one that is known to
        // be an address then is the list.
        let mut moves = Vec::new();
        for &block in flow.order {
            for (place, step) in flow.blocks[block].steps.iter().enumerate() {
                let key = (block, place);
                for value in values_in(&step.action) {
                    types.add_variables(value, variables, key);
                    types.note_all(value, false, variables, key);
                }
                types.follow(&step.action, variables, key, &mut moves);
            }
            if let Some(question) = &flow.blocks[block].question {
                types.add_variables(question, variables, (block, QUESTION));
                types.note_all(question, false, variables, (block, QUESTION));
            }
        }
        for &block in flow.order {
            for (place, step) in flow.blocks[block].steps.iter().enumerate() {
                if let Action::Return(value) = &step.action {
                    let node = types.node_of(value, variables, (block, place));
                    types.results.extend(node);
                }
            }
        }
        types.find_known(variables, origin);
        for (to, from, by) in moves {
            let to = types.root(to);
            if to == types.root(from) {
                let node = &mut types.nodes[to];
                match by {
                    Some(by) => node.step = Some(node.step.map_or(by, |step| step.min(by))),
                    None => node.is_mixed = true,
                }
            }
        }
        let mut bytes = Vec::new();
        for &block in flow.order {
            let steps = flow.blocks[block].steps.iter().enumerate();
            for (place, step) in steps {
                if let Action::Write {
                    size: 1, place: at, ..
                } = &step.action
                {
                    bytes.extend(types.list_of_bytes(at, variables, (block, place)));
                }
                for value in values_in(&step.action) {
                    types.find_bytes(value, variables, (block, place), &mut bytes);
                }
            }
            if let Some(question) = &flow.blocks[block].question {
                types.find_bytes(question, variables, (block, QUESTION), &mut bytes);
            }
        }
        for node in bytes {
            types.nodes[node].items.sizes |= bit(1);
        }
        types.decide(origin.known);
        types.give_ids();
        types
    }

    /// Everything that holds an address, by its node.
    fn find_holders(&mut self, variables: &Variables, origin: &Origin) {
        let mut holders: HashMap<usize, Vec<String>> = HashMap::new();
        for (&variable, &node) in &self.variables {
            if let Some(label) = variables.label_of(variable) {
                let held = holders.entry(self.root(node)).or_default();
                held.extend(label.ids().cloned());
            }
        }
        for (&slot, &node) in &self.slots {
            let held = holders.entry(self.root(node)).or_default();
            held.push(slot_id(slot, origin.is_part));
        }
        for (&place, &node) in &self.globals {
            let place = place.checked_sub(origin.base);
            if let Some(place) = place.and_then(|place| u32::try_from(place).ok()) {
                let held = holders.entry(self.root(node)).or_default();
                held.push(format!("@{place:x}"));
            }
        }
        for &node in &self.results {
            let held = holders.entry(self.root(node)).or_default();
            held.push(RESULT.to_string());
        }
        for held in holders.values_mut() {
            // What belongs to this function alone comes first.
            held.sort_unstable_by(|a, b| {
                let is_shared = |id: &String| id == RESULT || id.starts_with('@');
                (is_shared(a), a).cmp(&(is_shared(b), b))
            });
            held.dedup();
        }
        self.holders = holders;
    }

    /// Finds the structures that have a name already. Those with the same one are joined.
    fn find_known(&mut self, variables: &Variables, origin: &Origin) {
        self.find_holders(variables, origin);
        let known = origin.known;
        let mut open = Vec::new();
        let mut refused = Vec::new();
        for (&node, held) in &self.holders {
            match known.held_by(origin.function, held) {
                Some(Some(number)) => open.push((number, &held[0], node)),
                Some(None) => refused.push(node),
                None => {}
            }
        }
        open.sort_unstable_by(|a, b| b.cmp(a));
        let mut open: Vec<(u32, usize)> = open.iter().map(|&(n, _, node)| (n, node)).collect();
        let mut homes: BTreeMap<u32, usize> = BTreeMap::new();
        while let Some((number, node)) = open.pop() {
            let node = self.root(node);
            let Some(structure) = known.structures.get(&number) else {
                continue;
            };
            let is_other = homes
                .iter()
                .any(|(&other, &home)| other != number && self.root(home) == node);
            if is_other
                || self.nodes[node].items.sizes != 0
                || refused.iter().any(|&refused| self.root(refused) == node)
            {
                continue;
            }
            if let Some(&home) = homes.get(&number) {
                let home = self.root(home);
                if home == node {
                    continue;
                }
                self.join(home, node);
            }
            let node = self.root(node);
            homes.insert(number, node);
            for (offset, used) in &self.nodes[node].uses {
                let field = u32::try_from(*offset);
                let field = field.ok().and_then(|offset| structure.fields.get(&offset));
                let leads = field.and_then(|field| field.leads);
                open.extend(leads.zip(used.inner));
            }
        }
        for (number, home) in homes {
            self.numbers.entry(self.root(home)).or_insert(number);
        }
        self.find_holders(variables, origin);
    }

    /// Says how each address is called: by what holds it, or by the structure it stands in.
    fn give_ids(&mut self) {
        let held = self.holders.iter();
        let mut ids: BTreeMap<usize, String> =
            held.map(|(&node, held)| (node, held[0].clone())).collect();
        let mut open: Vec<(String, usize)> =
            ids.iter().map(|(&node, id)| (id.clone(), node)).collect();
        open.sort_unstable_by(|a, b| b.cmp(a));
        while let Some((id, node)) = open.pop() {
            let Some(Kind::Structure(_, fields)) = self.kinds.get(&node) else {
                continue;
            };
            for field in fields {
                if let Some(inner) = field.inner.map(|inner| self.root(inner))
                    && !ids.contains_key(&inner)
                {
                    let id = format!("{id}.{:x}", field.offset);
                    ids.insert(inner, id.clone());
                    open.push((id, inner));
                }
            }
        }
        self.ids = ids;
    }

    /// All addresses that have something to be called by. `arguments`: the places of the
    /// arguments in registers, and then where the first one on the stack is.
    pub fn seen(&self, flow: &Flow, variables: &Variables, arguments: (&[u8], i64)) -> Vec<Seen> {
        let mut outside: HashMap<usize, Vec<(u32, String)>> = HashMap::new();
        for &block in flow.order {
            // The variables that were put into the registers for the next call. In 32-bit programs
            // only the called function knows whether it takes them.
            let first = flow.order.first() == Some(&block);
            let mut given = [RCX, RDX].map(|place| {
                let first = variables.first(place).filter(|_| first);
                (place, first)
            });
            for (place, step) in flow.blocks[block].steps.iter().enumerate() {
                let key = (block, place);
                if let Action::Set(Variable::Register(register), _) = &step.action
                    && let Some(given) = given.iter_mut().find(|given| given.0 == *register)
                {
                    given.1 = variables.written(key, *register);
                }
                let Action::Call {
                    target,
                    arguments: values,
                    has_result,
                    ..
                } = &step.action
                else {
                    continue;
                };
                let given = std::mem::replace(&mut given, [(RCX, None), (RDX, None)]);
                let &Target::Place(to) = target else {
                    continue;
                };
                let mut add = |node: Option<usize>, id: String| {
                    if let Some(node) = node {
                        outside.entry(node).or_default().push((to, id));
                    }
                };
                for (count, value) in values.iter().enumerate() {
                    let id = match arguments.0.get(count) {
                        Some(register) => format!("{register}@start"),
                        None => {
                            let more = (count - arguments.0.len()) as i64;
                            slot_id(arguments.1 + more * i64::from(self.word), false)
                        }
                    };
                    add(self.node_of(value, variables, key), id);
                }
                let node = |variable: Option<u32>| {
                    let node = self.variables.get(&variable?)?;
                    Some(self.root(*node))
                };
                if arguments.0.is_empty() {
                    for (place, variable) in given {
                        add(node(variable), format!("{place}@start"));
                    }
                }
                if *has_result {
                    add(node(variables.written(key, RAX)), RESULT.to_string());
                }
            }
        }
        let all = self.ids.iter().map(|(&node, id)| {
            let inside = &self.nodes[node];
            let kind = self.kinds.get(&node);
            let pieces = match kind {
                Some(Kind::Structure(_, fields)) => fields.as_slice(),
                _ => &[],
            };
            let pieces = pieces.iter().filter_map(|field| {
                Some(Piece {
                    offset: field.offset.try_into().ok()?,
                    size: field.size,
                    is_decimal: field.is_decimal,
                })
            });
            Seen {
                id: id.clone(),
                holders: self.holders.get(&node).cloned().unwrap_or_default(),
                number: self.numbers.get(&node).copied(),
                pieces: pieces.collect(),
                is_structure: matches!(kind, Some(Kind::Structure(..))),
                is_other: inside.is_mixed
                    || inside.items.sizes != 0
                    || matches!(kind, Some(Kind::List(_))),
                outside: outside.remove(&node).unwrap_or_default(),
            }
        });
        all.collect()
    }

    /// What a word with a sign behind it stands for, as an `id` for `Known::rename`.
    /// Also says whether the structure is in `Known`.
    pub fn id_of(&self, sign: char, word: &str) -> Option<(String, bool)> {
        let (place, is_field) = match sign as u32 {
            sign @ STRUCTURE.. => (sign - STRUCTURE, false),
            sign => (sign.checked_sub(FIELD)?, true),
        };
        let node = *self.structures.get(place as usize)?;
        let id = self.ids.get(&node)?;
        let is_known = self.numbers.contains_key(&node);
        if !is_field {
            return Some((format!("struct {id}"), is_known));
        }
        let Some(Kind::Structure(_, fields)) = self.kinds.get(&node) else {
            return None;
        };
        let mut fields = fields.iter().chain(&self.others[place as usize]);
        let field = fields.find(|field| field.name.trim_end_matches(is_sign) == word)?;
        Some((format!("field {id} {:x}", field.offset), is_known))
    }

    #[cfg(test)]
    pub fn word(&self) -> u8 {
        self.word
    }

    fn root(&self, mut node: usize) -> usize {
        while let Some(above) = self.nodes[node].above {
            node = above;
        }
        node
    }

    fn add(&mut self) -> usize {
        self.nodes.push(Node::default());
        self.nodes.len() - 1
    }

    /// Every variable and place on the stack that is used gets a node.
    fn add_variables(&mut self, value: &Value, variables: &Variables, key: Key) {
        let word = self.word;
        // The value inside of a cut is seen right after it.
        let mut shown = 16;
        value.each(&mut |part| {
            match part {
                Value::Variable(Variable::Register(place)) => {
                    if let Some(variable) = variables.read(key, *place) {
                        self.add_variable(variable, *place);
                        self.measure(variable, *place, shown);
                    }
                }
                Value::Read { size, place } if *size == word => match **place {
                    Value::Stack(slot) => {
                        self.add_slot(slot);
                    }
                    Value::Number(place) => {
                        self.add_global(place);
                    }
                    _ => {}
                },
                _ => {}
            }
            shown = match part {
                Value::Cut { size, .. } => *size,
                _ => 16,
            };
        });
    }

    /// A copy takes all bytes, also if only some of them mean something. So the fewest count.
    fn measure(&mut self, variable: u32, place: u8, size: u8) {
        if (XMM0..FS).contains(&place) && size >= 4 {
            let known = self.decimals.entry(variable).or_insert(size);
            *known = size.min(*known);
        }
    }

    /// The type of a variable for large values.
    pub fn of_decimal(&self, variable: u32) -> &'static str {
        match self.decimals.get(&variable) {
            Some(4) => "f32",
            Some(8) => "f64",
            _ => "u128",
        }
    }

    fn add_variable(&mut self, variable: u32, place: u8) -> Option<usize> {
        if place >= XMM0 || place == RSP {
            return None;
        }
        if let Some(&node) = self.variables.get(&variable) {
            return Some(node);
        }
        let node = self.add();
        self.variables.insert(variable, node);
        Some(node)
    }

    fn add_slot(&mut self, slot: i64) -> usize {
        if let Some(&node) = self.slots.get(&slot) {
            return node;
        }
        let node = self.add();
        self.slots.insert(slot, node);
        node
    }

    fn add_global(&mut self, place: u64) -> usize {
        if let Some(&node) = self.globals.get(&place) {
            return node;
        }
        let node = self.add();
        self.globals.insert(place, node);
        node
    }

    /// Without the cut that changes nothing, because addresses are not longer.
    fn whole<'a>(&self, value: &'a Value) -> &'a Value {
        match value {
            Value::Cut { size, value } if *size >= self.word => self.whole(value),
            value => value,
        }
    }

    fn node_of(&self, value: &Value, variables: &Variables, key: Key) -> Option<usize> {
        match self.whole(value) {
            Value::Variable(Variable::Register(place)) if *place < XMM0 && *place != RSP => {
                let variable = variables.read(key, *place)?;
                self.variables.get(&variable).map(|&node| self.root(node))
            }
            Value::Read { size, place } if *size == self.word => {
                match **place {
                    Value::Stack(slot) => {
                        return self.slots.get(&slot).map(|&node| self.root(node));
                    }
                    Value::Number(place) => {
                        return self.globals.get(&place).map(|&node| self.root(node));
                    }
                    _ => {}
                }
                let parts = self.parts_of(place, *size, variables, key)?;
                let node = &self.nodes[parts.node];
                let used = match parts.index {
                    Some(_) => &node.items,
                    None => node.uses.get(&parts.offset)?,
                };
                used.inner.map(|inner| self.root(inner))
            }
            _ => None,
        }
    }

    /// Takes an address apart: where the whole begins, which item of a list, and how far behind it.
    fn parts_of<'a>(
        &self,
        place: &'a Value,
        size: u8,
        variables: &Variables,
        key: Key,
    ) -> Option<Parts<'a>> {
        let (rest, offset) = match self.whole(place) {
            Value::Pair {
                operation: Operation::Add,
                size: own,
                a,
                b,
            } => match **b {
                Value::Number(number) => (&**a, signed(*own, number)),
                _ => (place, 0),
            },
            _ => (place, 0),
        };
        let found = |base: &'a Value, index| {
            let node = self.node_of(base, variables, key)?;
            Some(Parts {
                base,
                node,
                index,
                offset,
            })
        };
        let Value::Pair {
            operation: Operation::Add,
            a,
            b,
            ..
        } = self.whole(rest)
        else {
            return found(rest, None);
        };
        if let Some(index) = self.index_in(b, size) {
            return found(a, Some(index));
        }
        if let Some(index) = self.index_in(a, size) {
            return found(b, Some(index));
        }
        if size != 1 {
            return None;
        }
        // Only an address that is known from another line.
        let is_known = |value: &Value| {
            let node = self.node_of(value, variables, key);
            node.is_some_and(|node| {
                let node = &self.nodes[node];
                !node.uses.is_empty() || node.items.sizes != 0
            })
        };
        match (is_known(a), is_known(b)) {
            (true, false) => found(a, Some(b)),
            (false, true) => found(b, Some(a)),
            _ => None,
        }
    }

    /// The number that is multiplied with the size of an item.
    fn index_in<'a>(&self, value: &'a Value, size: u8) -> Option<&'a Value> {
        let Value::Pair {
            operation, a, b, ..
        } = self.whole(value)
        else {
            return None;
        };
        let Value::Number(number) = **b else {
            return None;
        };
        let times = match operation {
            Operation::Multiply => number,
            Operation::ShiftLeft if number < 8 => 1 << number,
            _ => return None,
        };
        (times == size.into() && size > 1).then_some(a)
    }

    /// Notes every read inside of a value. `is_decimal`: what it gives is used as a decimal number.
    fn note_all(&mut self, value: &Value, is_decimal: bool, variables: &Variables, key: Key) {
        match value {
            Value::Number(_)
            | Value::Decimal { .. }
            | Value::Variable(_)
            | Value::Stack(_)
            | Value::Unknown(_) => {}
            Value::Read { size, place } => {
                if let (Value::Stack(slot), true) = (&**place, is_decimal) {
                    self.decimal_slots.insert(*slot);
                }
                self.note_all(place, false, variables, key);
                self.note(place, *size, is_decimal, variables, key);
            }
            Value::Cut { value, .. } | Value::Signed { value, .. } => {
                self.note_all(value, false, variables, key);
            }
            Value::Convert { how, value, .. } => {
                self.note_all(value, *how != Conversion::FromWhole, variables, key);
            }
            Value::Insert { whole, value, .. } => {
                self.note_all(whole, false, variables, key);
                self.note_all(value, false, variables, key);
            }
            Value::Pair {
                operation, a, b, ..
            } => {
                self.note_all(a, operation.is_decimal(), variables, key);
                self.note_all(b, operation.is_decimal(), variables, key);
            }
            Value::Choose(parts) => {
                let [question, yes, no] = &**parts;
                self.note_all(question, false, variables, key);
                self.note_all(yes, is_decimal, variables, key);
                self.note_all(no, is_decimal, variables, key);
            }
        }
    }

    /// Something is read or written at an address.
    fn note(&mut self, place: &Value, size: u8, is_decimal: bool, variables: &Variables, key: Key) {
        // Added variables that are not multiplied wait until it is known which one is the address.
        let Some(parts) = self.parts_of(place, size, variables, key) else {
            return;
        };
        if parts.index.is_some() && size == 1 {
            return;
        }
        let (node, offset, is_item) = (parts.node, parts.offset, parts.index.is_some());
        let next = self.nodes.len();
        let is_word = size == self.word;
        let node = &mut self.nodes[node];
        let used = match is_item {
            true => &mut node.items,
            false => node.uses.entry(offset).or_default(),
        };
        used.sizes |= bit(size);
        if is_decimal && matches!(size, 4 | 8) {
            used.decimals |= bit(size);
        }
        if is_word && used.inner.is_none() {
            used.inner = Some(next);
            self.add();
        }
    }

    /// What a step says about the things that it connects.
    fn follow(
        &mut self,
        action: &Action,
        variables: &Variables,
        key: Key,
        moves: &mut Vec<(usize, usize, Option<u64>)>,
    ) {
        match action {
            Action::Write { size, place, value } => {
                if let Value::Stack(slot) = place {
                    if *size == self.word {
                        let slot = self.add_slot(*slot);
                        if let Some(node) = self.node_of(value, variables, key) {
                            self.join(slot, node);
                        }
                    }
                    return;
                }
                if let Value::Number(place) = place
                    && *size == self.word
                {
                    let place = self.add_global(*place);
                    if let Some(node) = self.node_of(value, variables, key) {
                        self.join(place, node);
                    }
                    return;
                }
                self.note(place, *size, is_decimal(value), variables, key);
                let there = read(*size, place.clone());
                if let (Some(a), Some(b)) = (
                    self.node_of(&there, variables, key),
                    self.node_of(value, variables, key),
                ) {
                    self.join(a, b);
                }
            }
            Action::Set(Variable::Register(register), value) => {
                if holds_decimals(*register)
                    && let Value::Read { size, place } = value
                {
                    self.note(place, *size, true, variables, key);
                }
                let Some(variable) = variables.written(key, *register) else {
                    return;
                };
                if !matches!(value, Value::Number(_)) {
                    self.measure(variable, *register, value.size());
                }
                let Some(to) = self.add_variable(variable, *register) else {
                    return;
                };
                if let Some(from) = self.node_of(value, variables, key) {
                    self.join(to, from);
                    return;
                }
                let Value::Pair {
                    operation,
                    size,
                    a,
                    b,
                } = self.whole(value)
                else {
                    return;
                };
                let by = match (operation, &**b) {
                    (Operation::Add, Value::Number(number)) => {
                        Some(signed(*size, *number).unsigned_abs())
                    }
                    _ => None,
                };
                for side in [a, b] {
                    if let Some(from) = self.node_of(side, variables, key) {
                        moves.push((to, from, by));
                    }
                }
            }
            _ => {}
        }
    }

    /// Two nodes hold the same. Then everything behind them is the same too.
    fn join(&mut self, a: usize, b: usize) {
        let mut open = vec![(a, b)];
        while let Some((a, b)) = open.pop() {
            let (a, b) = (self.root(a), self.root(b));
            if a == b {
                continue;
            }
            // The one with more in it stays, so each of them is moved O(log n) times.
            let weight = |node: usize| self.nodes[node].members + self.nodes[node].uses.len();
            let (stays, goes) = if weight(a) >= weight(b) {
                (a, b)
            } else {
                (b, a)
            };
            let gone = std::mem::take(&mut self.nodes[goes]);
            self.nodes[goes].above = Some(stays);
            let node = &mut self.nodes[stays];
            node.members += gone.members + 1;
            node.is_mixed |= gone.is_mixed;
            node.step = node.step.into_iter().chain(gone.step).min();
            let mut add = |to: &mut Use, from: Use| {
                to.sizes |= from.sizes;
                to.decimals |= from.decimals;
                match (to.inner, from.inner) {
                    (Some(a), Some(b)) => open.push((a, b)),
                    (None, inner) => to.inner = inner,
                    _ => {}
                }
            };
            add(&mut node.items, gone.items);
            for (offset, used) in gone.uses {
                add(node.uses.entry(offset).or_default(), used);
            }
        }
    }

    /// The list, if single bytes are used behind two added variables.
    fn list_of_bytes(&self, place: &Value, variables: &Variables, key: Key) -> Option<usize> {
        let parts = self.parts_of(place, 1, variables, key)?;
        parts.index.map(|_| parts.node)
    }

    fn find_bytes(&self, value: &Value, variables: &Variables, key: Key, found: &mut Vec<usize>) {
        value.each(&mut |part| {
            if let Value::Read { size: 1, place } = part {
                found.extend(self.list_of_bytes(place, variables, key));
            }
        });
    }

    fn decide(&mut self, known: &Known) {
        let mut used = HashSet::new();
        let mut words: HashMap<usize, String> = HashMap::new();
        let mut numbers: Vec<_> = self.numbers.iter().collect();
        numbers.sort_unstable_by_key(|(_, number)| **number);
        for (&node, number) in numbers {
            let name = known.structures.get(number).map(|known| &known.name);
            if let Some(name) = name.filter(|name| !name.is_empty()) {
                words.insert(node, free_word(as_name(name), &mut used));
            }
        }
        for place in 0..self.nodes.len() {
            let node = &self.nodes[place];
            if node.above.is_some() {
                continue;
            }
            let field = |offset: i64, used: &Use, size: u8| Field {
                name: String::new(),
                offset,
                size,
                is_decimal: used.decimals & bit(size) != 0,
                inner: used.inner.filter(|_| size == self.word),
            };
            let items = node.items.sizes;
            if items.count_ones() == 1 {
                let item = field(0, &node.items, largest(items));
                // A list and a structure at once is neither.
                let is_item = |(&offset, used): (&i64, &Use)| {
                    offset % i64::from(item.size) == 0 && used.sizes == items
                };
                if node.uses.iter().all(is_item) {
                    self.kinds.insert(place, Kind::List(item));
                }
                continue;
            }
            // What the user says counts more than a guess.
            if items != 0 || node.is_mixed && !self.numbers.contains_key(&place) {
                continue;
            }
            let mut fields = fields_of(&node.uses, field);
            let end = fields
                .iter()
                .map(|field| field.offset + i64::from(field.size))
                .max();
            let fits = node
                .step
                .is_none_or(|step| end.unwrap_or(0).unsigned_abs() <= step);
            // One number right at the address could be anything.
            let is_whole = fields.len() > 1 || fields.iter().any(|field| field.offset > 0);
            let number = self.numbers.get(&place);
            let known = number.and_then(|number| known.structures.get(number));
            if is_whole && fits || known.is_some() {
                let number = self.structures.len();
                self.structures.push(place);
                let word = words.remove(&place).unwrap_or_else(|| {
                    let mut free = (number..).map(structure_name);
                    free.find(|name| used.insert(name.clone()))
                        .unwrap_or_default()
                });
                self.names.push(signed_word(word, STRUCTURE, number));
                let mut others = Vec::new();
                for (&offset, other) in known.iter().flat_map(|known| &known.fields) {
                    let end = i64::from(offset) + i64::from(other.size);
                    let before = fields.partition_point(|field| field.offset < end);
                    let before = before.checked_sub(1).map(|before| &fields[before]);
                    if other.size > 0
                        && before.is_none_or(|field| {
                            field.offset + i64::from(field.size) <= offset.into()
                        })
                    {
                        others.push(Field {
                            name: String::new(),
                            offset: offset.into(),
                            size: other.size,
                            is_decimal: other.is_decimal,
                            inner: None,
                        });
                    }
                }
                let mut used = HashSet::new();
                let mut all: Vec<&mut Field> = fields.iter_mut().chain(&mut others).collect();
                // Names of the user come first, and the others need no number then.
                for is_given in [true, false] {
                    for field in &mut all {
                        let offset = u32::try_from(field.offset).ok();
                        let given = known.zip(offset).and_then(|(k, o)| k.fields.get(&o));
                        let given = given.map(|field| &field.name).filter(|n| !n.is_empty());
                        if given.is_some() != is_given {
                            continue;
                        }
                        let word = match given {
                            Some(name) => free_word(as_name(name), &mut used),
                            None => format!("field_{:x}", field.offset),
                        };
                        field.name = signed_word(word, FIELD, number);
                    }
                }
                self.others.push(others);
                self.kinds.insert(place, Kind::Structure(number, fields));
            }
        }
    }

    /// The structure or list that an address belongs to. `size`: of what is read or written there.
    pub fn spot<'a>(
        &self,
        place: &'a Value,
        size: u8,
        variables: &Variables,
        key: Key,
    ) -> Option<Spot<'a>> {
        let Parts {
            base,
            node,
            index,
            offset,
        } = self.parts_of(place, size, variables, key)?;
        let (field, what) = match self.kinds.get(&node)? {
            Kind::Structure(_, fields) => {
                let field = fields.iter().find(|field| field.offset == offset)?;
                (field, What::Field)
            }
            Kind::List(item) => {
                let more = offset / i64::from(item.size);
                let is_item = offset % i64::from(item.size) == 0 && size == item.size;
                (is_item.then_some(item)?, What::Item { index, more })
            }
        };
        (index.is_none() || matches!(what, What::Item { .. })).then(|| Spot {
            base,
            field: field.clone(),
            what,
        })
    }

    /// The type of what a node holds, if it is the address of something that is known.
    fn name_of(&self, node: usize) -> Option<String> {
        match self.kinds.get(&self.root(node))? {
            Kind::Structure(number, _) => Some(format!("&mut {}", self.names[*number])),
            // A list of lists without end has no name.
            Kind::List(item) => {
                let mut item = item;
                let mut depth = 1;
                while let Some(Kind::List(inner)) = item
                    .inner
                    .and_then(|inner| self.kinds.get(&self.root(inner)))
                {
                    depth += 1;
                    item = inner;
                    if depth > 3 {
                        return None;
                    }
                }
                let inner = self.field_type(item);
                Some(format!(
                    "{}{inner}{}",
                    "&mut [".repeat(depth),
                    "]".repeat(depth)
                ))
            }
        }
    }

    fn field_type(&self, field: &Field) -> String {
        let bits = u32::from(field.size) * 8;
        match field.inner.and_then(|inner| self.name_of(inner)) {
            Some(name) => name,
            None if field.is_decimal => format!("f{bits}"),
            None => format!("u{bits}"),
        }
    }

    pub fn of_variable(&self, variable: u32) -> Option<String> {
        self.name_of(*self.variables.get(&variable)?)
    }

    pub fn of_slot(&self, slot: i64) -> Option<String> {
        self.name_of(*self.slots.get(&slot)?)
    }

    pub fn is_decimal_slot(&self, slot: i64) -> bool {
        self.decimal_slots.contains(&slot)
    }

    /// The type of a value, if it is an address of something that is known.
    pub fn of_value(&self, value: &Value, variables: &Variables, key: Key) -> Option<String> {
        self.name_of(self.node_of(value, variables, key)?)
    }

    /// Each structure: its name, its fields with their types, and the variables and places on the
    /// stack that hold its address.
    pub fn structures(&self) -> Vec<Structure> {
        let mut holders: HashMap<usize, (BTreeSet<u32>, BTreeSet<i64>)> = HashMap::new();
        for (&variable, &node) in &self.variables {
            let holder = holders.entry(self.root(node)).or_default();
            holder.0.insert(variable);
        }
        for (&slot, &node) in &self.slots {
            holders.entry(self.root(node)).or_default().1.insert(slot);
        }
        let all = self.structures.iter().enumerate();
        all.filter_map(|(number, node)| {
            let Kind::Structure(_, fields) = self.kinds.get(node)? else {
                return None;
            };
            let mut fields: Vec<&Field> = fields.iter().chain(&self.others[number]).collect();
            fields.sort_by_key(|field| field.offset);
            let (variables, slots) = holders.remove(node).unwrap_or_default();
            Some(Structure {
                name: self.names[number].clone(),
                fields: fields
                    .into_iter()
                    .map(|field| format!("{}: {}", field.name, self.field_type(field)))
                    .collect(),
                variables: variables.into_iter().collect(),
                slots: slots.into_iter().collect(),
            })
        })
        .collect()
    }
}

pub struct Structure {
    pub name: String,
    pub fields: Vec<String>,
    pub variables: Vec<u32>,
    pub slots: Vec<i64>,
}

/// The fields that do not overlap. Long values are often only copies of several fields at once, so
/// the short ones come first.
fn fields_of(uses: &BTreeMap<i64, Use>, field: impl Fn(i64, &Use, u8) -> Field) -> Vec<Field> {
    let short = bit(9) - 1;
    let inside = uses.range(0..LONGEST_STRUCTURE);
    let (first, last): (Vec<_>, Vec<_>) = inside.partition(|(_, used)| used.sizes & short != 0);
    let mut fields: BTreeMap<i64, Field> = BTreeMap::new();
    for (&offset, used) in first.into_iter().chain(last) {
        let sizes = match used.sizes & short {
            0 => used.sizes,
            sizes => sizes,
        };
        let new = field(offset, used, largest(sizes));
        let end = offset + i64::from(new.size);
        let before = fields.range(..end).next_back();
        if before.is_none_or(|(_, before)| before.offset + i64::from(before.size) <= offset) {
            fields.insert(offset, new);
        }
    }
    fields.into_values().collect()
}

// The words for structures and fields carry a sign that is not shown: the same word can stand for
// fields of several structures, and only here it is known which one is meant. These letters never
// come from a file, because those are escaped. The number of the structure is added.
const FIELD: u32 = 0xF_0000;
const STRUCTURE: u32 = 0x10_0000;
const MOST_SIGNS: usize = 0xFFFD;

pub fn is_sign(letter: char) -> bool {
    letter as u32 >= FIELD
}

fn signed_word(mut word: String, kind: u32, number: usize) -> String {
    let sign = (number < MOST_SIGNS).then(|| char::from_u32(kind + number as u32));
    word.extend(sign.flatten());
    word
}

/// Makes a word that Rust allows and that nothing else has.
fn free_word(mut word: String, used: &mut HashSet<String>) -> String {
    let is_number = |rest: &str| rest.chars().all(|letter| letter.is_ascii_hexdigit());
    if TAKEN.contains(&word.as_str()) || word.strip_prefix("field_").is_some_and(is_number) {
        word.push_str("_value");
    }
    let mut free = word.clone();
    let mut number = 2;
    while !used.insert(free.clone()) {
        free = format!("{word}_{number}");
        number += 1;
    }
    free
}

/// `A` to `Z`, and then `A2`.
fn structure_name(number: usize) -> String {
    let letter = char::from(b'A' + (number % 26) as u8);
    match number / 26 {
        0 => letter.to_string(),
        round => format!("{letter}{}", round + 1),
    }
}
