//! Gives each value in a register a name of its own.
//!
//! A processor has few registers, so a function uses the same one for different things, one after
//! the other. Here it is followed which writes and reads belong together: those are one variable.
//!
//! Each block starts with one node for each register. It is joined with what the blocks before it
//! leave there, if somebody still needs it. O(n) steps, apart from the search for what is needed.

use std::collections::{HashMap, HashSet};

use super::as_name;
use super::calls::names::Names;
use super::flow::{Flow, registers_in, values_in, written_by};
use super::lift::{Action, Block, Target};
use super::value::*;
use super::write::register_name;

/// The registers before this one are followed, but not the top of the stack, `fs` and `gs`.
const FOLLOWED: usize = PLACES as usize;
/// Stands for the question behind the steps of a block.
pub const QUESTION: usize = usize::MAX;

/// A register, and the variable in it.
type Held = (u8, u32);

#[derive(Default)]
pub struct Variables {
    /// What the registers hold that a step reads.
    reads: HashMap<(usize, usize), Vec<Held>>,
    /// What they hold after it, if it changes them.
    writes: HashMap<(usize, usize), Vec<Held>>,
    /// The arguments, and everything else that is there at the start.
    at_start: Vec<Held>,
    /// How each variable is called.
    labels: HashMap<u32, Label>,
}

impl Label {
    /// Its `id`, and those of its copies.
    pub fn ids(&self) -> impl Iterator<Item = &String> {
        [&self.id].into_iter().chain(&self.others)
    }
}

#[derive(Debug, Clone)]
pub struct Label {
    /// Something that stays the same when the file is opened again.
    pub id: String,
    /// Registers that hold several variables get a number behind their name from the second on.
    pub number: u32,
    /// A name from the user, or from a function of Windows.
    pub name: Option<String>,
    /// The register that it is called after. Copies in other registers are the same variable.
    pub place: u8,
    /// What copies were called before they were joined with this. The user may have named them.
    others: Vec<String>,
    /// The most bytes of it that something uses.
    pub size: u8,
    /// The text of an instruction names the register, so it cannot be called anything else.
    pub is_fixed: bool,
    /// Steps write only a part of it, or it holds decimal numbers.
    is_special: bool,
}

/// How much a name says. The best one wins, and then the first one.
const RESULT: u8 = 3;
const ARGUMENT: u8 = 2;
const VAGUE: u8 = 1;
const VAGUE_NAMES: [&str; 8] = [
    "address", "buffer", "count", "data", "flags", "handle", "size", "text",
];
/// Words that mean something else in the Rust view.
const TAKEN: [&str; 30] = [
    "as", "asm", "break", "call", "continue", "copy", "else", "false", "fill", "flags", "fn",
    "for", "if", "in", "let", "loop", "match", "mut", "next", "pop", "push", "read", "ref",
    "return", "self", "target", "true", "type", "while", "write",
];

/// What a name is for.
enum Named {
    Variable(u32),
    Slot(i64),
}

fn slot_in(value: &Value) -> Option<i64> {
    match value {
        Value::Stack(slot) => Some(*slot),
        _ => None,
    }
}

/// Makes a name that Rust allows and that nothing else has.
fn free_name(is_arm: bool, name: &str, used: &mut HashSet<String>) -> String {
    let mut name = as_name(name);
    let is_register = (0..FOLLOWED as u8).any(|place| {
        [1, 2, 4, 8]
            .iter()
            .any(|&size| register_name(is_arm, place, size) == name)
    });
    let is_place = ["local_", "arg_", "stack_", "is_"];
    if TAKEN.contains(&name.as_str())
        || is_register
        || is_place.iter().any(|start| name.starts_with(start))
    {
        name.push_str("_value");
    }
    let mut free = name.clone();
    let mut number = 2;
    while !used.insert(free.clone()) {
        free = format!("{name}_{number}");
        number += 1;
    }
    free
}

struct Groups(Vec<u32>);

impl Groups {
    fn add(&mut self) -> u32 {
        self.0.push(self.0.len() as u32);
        self.0.len() as u32 - 1
    }

    fn find(&mut self, mut node: u32) -> u32 {
        while self.0[node as usize] != node {
            let above = self.0[self.0[node as usize] as usize];
            self.0[node as usize] = above;
            node = above;
        }
        node
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        // The older one wins, so that the result does not depend on the order.
        self.0[a.max(b) as usize] = a.min(b);
    }
}

impl Variables {
    pub fn find(flow: &Flow) -> Variables {
        let is_followed = |place: usize| ![RSP, FS, GS].contains(&(place as u8));
        let followed = || (0..FOLLOWED).filter(|&place| is_followed(place));
        let count = flow.blocks.len();
        let mut groups = Groups((0..(count * FOLLOWED) as u32).collect());
        let start_of = |block: usize, place: usize| (block * FOLLOWED + place) as u32;

        let mut found = Variables::default();
        let mut at_end: Vec<Option<Vec<u32>>> = vec![None; count];
        // Registers whose name stands in the text of an instruction.
        let mut named = 0_u128;
        let mut all: Vec<Vec<u32>> = vec![Vec::new(); FOLLOWED];
        let mut parts = HashSet::new();
        for &block in flow.order {
            let mut now: Vec<u32> = (0..FOLLOWED).map(|place| start_of(block, place)).collect();
            for (place, step) in flow.blocks[block].steps.iter().enumerate() {
                let read = match &step.action {
                    Action::Raw { reads, writes, .. } => {
                        named |= reads | writes;
                        *reads
                    }
                    action => values_in(action).fold(0, |sum, value| sum | registers_in(value)),
                };
                let held = |now: &[u32], registers: Places| {
                    let places = followed().filter(|&place| registers >> place & 1 == 1);
                    let held = places.map(|place| (place as u8, now[place]));
                    held.collect::<Vec<Held>>()
                };
                let before = held(&now, read);
                let mut written = written_by(&step.action);
                if let Action::Call { keeps_all, .. } = &step.action {
                    // What the called function leaves in them has no name, but it is another value.
                    written |= flow.changed(*keeps_all);
                }
                for register in followed().filter(|&place| written >> place & 1 == 1) {
                    let old = now[register];
                    now[register] = groups.add();
                    all[register].push(now[register]);
                    if let Action::Set(_, value) = &step.action
                        && keeps_old(register as u8, value)
                    {
                        groups.join(old, now[register]);
                        if matches!(value, Value::Insert { .. }) {
                            parts.insert(old);
                        }
                    }
                }
                let after = held(&now, written);
                if !before.is_empty() {
                    found.reads.insert((block, place), before);
                }
                if !after.is_empty() {
                    found.writes.insert((block, place), after);
                }
            }
            if let Some(question) = &flow.blocks[block].question {
                let places = followed().filter(|&place| registers_in(question) >> place & 1 == 1);
                let held = places.map(|place| (place as u8, now[place])).collect();
                found.reads.insert((block, QUESTION), held);
            }
            at_end[block] = Some(now);
        }

        let needed = flow.needed_at_start();
        for &block in flow.order {
            let Some(now) = &at_end[block] else { continue };
            for &next in &flow.ways[block] {
                for place in followed().filter(|&place| needed[next] >> place & 1 == 1) {
                    groups.join(now[place], start_of(next, place));
                }
            }
        }
        if let Some(&first) = flow.order.first() {
            let places = followed().filter(|&place| needed[first] >> place & 1 == 1);
            found.at_start = places
                .map(|place| (place as u8, start_of(first, place)))
                .collect();
        }
        // The text of an instruction cannot say which of several variables it means.
        for place in followed().filter(|&place| named >> place & 1 == 1) {
            let starts = flow.order.iter().map(|&block| start_of(block, place));
            let nodes: Vec<u32> = starts.chain(all[place].iter().copied()).collect();
            nodes.windows(2).for_each(|two| groups.join(two[0], two[1]));
        }

        let lists = found.reads.values_mut().chain(found.writes.values_mut());
        for held in lists.chain([&mut found.at_start]) {
            held.iter_mut()
                .for_each(|(_, node)| *node = groups.find(*node));
        }
        let parts: HashSet<u32> = parts.into_iter().map(|node| groups.find(node)).collect();
        found.label(&flow.blocks, flow.order, named, &parts, flow.is_arm);
        let copies = found.find_copies(flow, &parts);
        if !copies.is_empty() {
            found.join_copies(&copies, |found| {
                found.label(&flow.blocks, flow.order, named, &parts, flow.is_arm);
            });
        }
        found
    }

    /// The copies of a variable in another register, and which one they are a copy of. They only
    /// count if both always hold the same: each has one place where it gets its value.
    fn find_copies(&self, flow: &Flow, parts: &HashSet<u32>) -> HashMap<u32, u32> {
        let mut written: HashMap<u32, Vec<(usize, usize)>> = HashMap::new();
        for (&key, held) in &self.writes {
            for &(_, node) in held {
                written.entry(node).or_default().push(key);
            }
        }
        let is_first = |node: u32| self.at_start.iter().any(|held| held.1 == node);
        let can_join = |node: u32| {
            let label = self.labels.get(&node);
            label.is_some_and(|label| !label.is_fixed) && !parts.contains(&node)
        };
        let is_short = |node: u32| self.labels.get(&node).is_some_and(|label| label.size <= 4);
        let mut copies: HashMap<u32, u32> = HashMap::new();
        for &block in flow.order {
            for (place, step) in flow.blocks[block].steps.iter().enumerate() {
                let key = (block, place);
                let Some((from, to, is_whole)) = copied(&step.action) else {
                    continue;
                };
                let (Some(source), Some(copy)) = (self.read(key, from), self.written(key, to))
                else {
                    continue;
                };
                // The first one of a row of copies.
                let mut first = source;
                while let Some(&before) = copies.get(&first) {
                    first = before;
                }
                let is_single = written.get(&copy).is_some_and(|keys| keys.len() == 1);
                let fits = is_whole || is_short(copy) && is_short(first);
                if !is_single || is_first(copy) || copy == first || !fits {
                    continue;
                }
                let sets = written.get(&first).map_or(&[][..], Vec::as_slice);
                let is_steady = match sets {
                    [] => is_first(first),
                    // In a loop the copy still holds the old value until it is made again.
                    [(other, before)] if *other == block && *before < place && !is_first(first) => {
                        (*before..=place).all(|place| {
                            let reads = self.reads.get(&(block, place));
                            reads.is_none_or(|held| held.iter().all(|held| held.1 != copy))
                        })
                    }
                    _ => false,
                };
                if is_steady && can_join(copy) && can_join(first) {
                    copies.insert(copy, first);
                }
            }
        }
        copies
    }

    fn join_copies(&mut self, copies: &HashMap<u32, u32>, label: impl Fn(&mut Variables)) {
        let first_of = |mut node: u32| {
            while let Some(&before) = copies.get(&node) {
                node = before;
            }
            node
        };
        let lists = self.reads.values_mut().chain(self.writes.values_mut());
        for held in lists.chain([&mut self.at_start]) {
            held.iter_mut().for_each(|held| held.1 = first_of(held.1));
        }
        let old = std::mem::take(&mut self.labels);
        label(self);
        for &copy in copies.keys() {
            if let (Some(old), Some(label)) = (old.get(&copy), self.labels.get_mut(&first_of(copy)))
            {
                label.others.push(old.id.clone());
            }
        }
        self.labels
            .values_mut()
            .for_each(|label| label.others.sort_unstable());
    }

    /// Whether a step only gives a variable its own value again.
    pub fn is_same(&self, key: (usize, usize), action: &Action) -> bool {
        let Some((from, to, _)) = copied(action) else {
            return false;
        };
        let (from, to) = (self.read(key, from), self.written(key, to));
        from.is_some() && from == to
    }

    fn label(
        &mut self,
        blocks: &[Block],
        order: &[usize],
        named: Places,
        parts: &HashSet<u32>,
        is_arm: bool,
    ) {
        let mut counts = [0_u32; FOLLOWED];
        let mut labels: HashMap<u32, Label> = HashMap::new();
        // For a variable that is there at the start, no instruction writes it first.
        let mut note = |(place, node): Held, address: Option<u32>| {
            labels.entry(node).or_insert_with(|| {
                counts[place as usize] += 1;
                // Names that were given before there was ARM must still find their variable.
                let known = match place {
                    XMM0.. if !is_arm => place - 16,
                    place => place,
                };
                let id = match address {
                    Some(address) => format!("{known}@{address:x}"),
                    None => format!("{known}@start"),
                };
                Label {
                    id,
                    number: counts[place as usize],
                    name: None,
                    place,
                    others: Vec::new(),
                    size: 0,
                    is_fixed: named >> place & 1 == 1,
                    is_special: place >= XMM0 || parts.contains(&node),
                }
            });
        };
        for &held in &self.at_start {
            note(held, None);
        }
        for &block in order {
            let steps = blocks[block].steps.iter().enumerate();
            for (place, step) in steps {
                let key = (block, place);
                // What a called function leaves only gets a name if something reads it.
                let is_call = matches!(step.action, Action::Call { .. });
                let reads = self.reads.get(&key).into_iter().flatten();
                let writes = self.writes.get(&key).into_iter().flatten();
                let has_result = matches!(
                    step.action,
                    Action::Call {
                        has_result: true,
                        ..
                    }
                );
                let writes = writes.filter(|held| !is_call || has_result && held.0 == RAX);
                for &held in reads.chain(writes) {
                    note(held, Some(step.address));
                }
            }
            for &held in self.reads.get(&(block, QUESTION)).into_iter().flatten() {
                let last = blocks[block].steps.last().map_or(0, |step| step.address);
                note(held, Some(last));
            }
        }
        self.labels = labels;
        for &block in order {
            let steps = blocks[block].steps.iter().enumerate();
            for (place, step) in steps {
                values_in(&step.action).for_each(|value| self.measure((block, place), value));
                if let Action::Set(Variable::Register(register), value) = &step.action
                    && let Some(node) = self.written((block, place), *register)
                    && let Some(label) = self.labels.get_mut(&node)
                {
                    label.size = label.size.max(value.size().clamp(4, 8));
                }
            }
            if let Some(question) = &blocks[block].question {
                self.measure((block, QUESTION), question);
            }
        }
    }

    /// Notes how many bytes of each variable a value uses.
    fn measure(&mut self, key: (usize, usize), value: &Value) {
        let mut sizes: HashMap<u8, u8> = HashMap::new();
        // The value inside of a cut is seen right after it.
        let mut shown = 8;
        value.each(&mut |part| {
            if let Value::Variable(Variable::Register(place)) = part {
                let known = sizes.entry(*place).or_default();
                *known = shown.max(*known);
            }
            shown = match part {
                Value::Cut { size, .. } => *size,
                _ => 8,
            };
        });
        for (place, size) in sizes {
            if let Some(node) = self.read(key, place)
                && let Some(label) = self.labels.get_mut(&node)
            {
                label.size = label.size.max(size);
            }
        }
    }

    /// The variable that a step finds in a register.
    pub fn read(&self, key: (usize, usize), place: u8) -> Option<u32> {
        find(self.reads.get(&key)?, place)
    }

    /// The variable that a step leaves in a register.
    pub fn written(&self, key: (usize, usize), place: u8) -> Option<u32> {
        find(self.writes.get(&key)?, place)
    }

    pub fn first(&self, place: u8) -> Option<u32> {
        find(&self.at_start, place)
    }

    pub fn label_of(&self, variable: u32) -> Option<&Label> {
        self.labels.get(&variable)
    }

    /// Gives names to the variables. Those of the user come first, by the `id` of a variable. The
    /// others come from the functions of Windows that give them back or take them. Returns the
    /// names of places on the stack. `called`: the name of a function; `slot_id`: what a place on
    /// the stack is called without a name.
    pub fn give_names(
        &mut self,
        flow: &Flow,
        given: &HashMap<String, String>,
        called: impl Fn(&Target) -> Option<&'static Names>,
        slot_id: impl Fn(i64) -> String,
    ) -> HashMap<i64, String> {
        let mut ideas: Vec<(Named, u8, &str)> = Vec::new();
        let mut slots = HashSet::new();
        for &block in flow.order {
            let steps = flow.blocks[block].steps.iter().enumerate();
            for (place, step) in steps {
                if let Action::Write { place, .. } = &step.action {
                    place.each(&mut |part| slots.extend(slot_in(part)));
                }
                for value in values_in(&step.action) {
                    value.each(&mut |part| slots.extend(slot_in(part)));
                }
                let Action::Call {
                    target,
                    arguments,
                    has_result,
                    ..
                } = &step.action
                else {
                    continue;
                };
                let Some(names) = called(target) else {
                    continue;
                };
                let key = (block, place);
                if let (true, Some(name), Some(node)) =
                    (*has_result, names.result, self.written(key, RAX))
                {
                    ideas.push((Named::Variable(node), RESULT, name));
                }
                // With more of them, a long number is in two places, or the count is a guess.
                if arguments.len() > names.arguments.len() {
                    continue;
                }
                for (value, &name) in arguments.iter().zip(&names.arguments) {
                    let named = match value {
                        Value::Variable(Variable::Register(place)) => {
                            self.read(key, *place).map(Named::Variable)
                        }
                        Value::Cut { value, .. } => match **value {
                            Value::Variable(Variable::Register(place)) => {
                                self.read(key, place).map(Named::Variable)
                            }
                            _ => None,
                        },
                        Value::Read { place, .. } => slot_in(place).map(Named::Slot),
                        value => slot_in(value).map(Named::Slot),
                    };
                    let weight = match VAGUE_NAMES.contains(&name) {
                        true => VAGUE,
                        false => ARGUMENT,
                    };
                    ideas.extend(named.map(|named| (named, weight, name)));
                }
            }
            if let Some(question) = &flow.blocks[block].question {
                question.each(&mut |part| slots.extend(slot_in(part)));
            }
        }
        ideas.sort_by_key(|(_, weight, _)| std::cmp::Reverse(*weight));

        let mut used = HashSet::new();
        let mut slots: Vec<i64> = slots.into_iter().collect();
        slots.sort_unstable();
        let mut slot_names = HashMap::new();
        for slot in slots {
            if let Some(name) = given.get(&slot_id(slot)) {
                slot_names.insert(slot, free_name(flow.is_arm, name, &mut used));
            }
        }
        let mut labels: Vec<(u32, &mut Label)> = self
            .labels
            .iter_mut()
            .map(|(&node, label)| (node, label))
            .collect();
        labels.sort_unstable_by_key(|(node, _)| *node);
        for (_, label) in &mut labels {
            let name = label.ids().find_map(|id| given.get(id));
            if let (Some(name), false) = (name, label.is_fixed) {
                label.name = Some(free_name(flow.is_arm, name, &mut used));
            }
        }
        for (named, _, name) in ideas {
            match named {
                Named::Slot(slot) => {
                    slot_names
                        .entry(slot)
                        .or_insert_with(|| free_name(flow.is_arm, name, &mut used));
                }
                Named::Variable(node) => {
                    if let Some(label) = self.labels.get_mut(&node)
                        && label.name.is_none()
                        && !label.is_fixed
                        && !label.is_special
                    {
                        label.name = Some(free_name(flow.is_arm, name, &mut used));
                    }
                }
            }
        }
        slot_names
    }

    #[cfg(test)]
    pub fn all_written(&self, key: (usize, usize)) -> &[Held] {
        self.writes.get(&key).map_or(&[], Vec::as_slice)
    }

    #[cfg(test)]
    pub fn all_read(&self, key: (usize, usize)) -> &[Held] {
        self.reads.get(&key).map_or(&[], Vec::as_slice)
    }

    #[cfg(test)]
    pub fn all_first(&self) -> &[Held] {
        &self.at_start
    }
}

/// From where to where a step copies a register, and whether all of its bytes.
fn copied(action: &Action) -> Option<(u8, u8, bool)> {
    let Action::Set(Variable::Register(to), value) = action else {
        return None;
    };
    let (from, is_whole) = match value {
        Value::Variable(Variable::Register(from)) => (*from, true),
        Value::Cut { size: 4, value } => match **value {
            Value::Variable(Variable::Register(from)) => (from, false),
            _ => return None,
        },
        _ => return None,
    };
    let is_followed = |place: u8| place < FS && place != RSP;
    let is_same_kind = (from < XMM0) == (*to < XMM0);
    (from != *to && is_same_kind && is_followed(from) && is_followed(*to))
        .then_some((from, *to, is_whole))
}

fn find(held: &[Held], place: u8) -> Option<u32> {
    let mut held = held.iter();
    held.find(|(other, _)| *other == place)
        .map(|&(_, node)| node)
}

/// Whether a register is only changed a bit, such as `x += 1`, or only a part of it. Then it is
/// still the same variable.
pub fn keeps_old(place: u8, value: &Value) -> bool {
    let is_old = |value: &Value| match value {
        Value::Cut { value, .. } => **value == register(place),
        value => *value == register(place),
    };
    match value {
        Value::Insert { whole, .. } => is_old(whole),
        Value::Pair { operation, a, .. } => is_old(a) && !operation.is_question(),
        _ => false,
    }
}
