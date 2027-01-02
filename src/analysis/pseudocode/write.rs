//! Writes calculations and steps as Rust.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};

use super::flow::{Flow, registers_in, values_in};
use super::lift::floats::FLOAT_RESULT;
use super::lift::{Action, Block, Step, Target, rules_for};
use super::structure::{Node, Test, Ways, has};
use super::types::{Types, What, is_sign};
use super::value::*;
use super::variables::{QUESTION, Variables};
use super::{RustLine, RustMark, as_name};
use crate::analysis::Program;

const LONGEST_TEXT: usize = 80;
/// A longer structure gets a line for each field.
const LONGEST_STRUCTURE: usize = 100;
/// So many variables are named beside a structure.
const MOST_HOLDERS: usize = 8;

// How strongly the parts of a calculation belong together. Weaker parts get brackets.
const WHOLE: u8 = 10;
const UNARY: u8 = 9;
const CAST: u8 = 8;
const COMPARE: u8 = 1;
const LOOSE: u8 = 0;
// Only for questions that are joined.
const OR: u8 = 2;
const AND: u8 = 3;

const NAMES: [&str; 16] = [
    "rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13",
    "r14", "r15",
];
/// How Windows programs find the block about their own thread.
const SEGMENTS: [&str; 2] = ["fs", "gs"];

pub struct Writer<'a> {
    program: &'a Program,
    blocks: &'a [Block],
    ways: &'a [Ways],
    /// The full address of each block. It is also its label.
    starts: Vec<u64>,
    /// The numbers of a `switch` at the end of each block, and where they lead.
    switches: Vec<&'a [(u32, u32)]>,
    /// How many bytes are used of each place on the stack; 0 if that is not always the same.
    slots: HashMap<i64, u8>,
    /// The questions that are answered in several places.
    shared: HashSet<u32>,
    /// The stack pointer itself is part of a calculation.
    shows_stack: bool,
    /// The code belongs to another function, and only that one knows what stands on the stack.
    pub is_part: bool,
    /// The result can be a whole or a decimal number.
    pub has_open_result: bool,
    /// The loops and labelled blocks around the current line. A label only counts for `break`.
    around: Vec<Option<usize>>,
    pub lines: Vec<RustLine>,
    pub depth: usize,
    variables: &'a Variables,
    types: &'a Types,
    slot_names: HashMap<i64, String>,
    /// The block and the step that is written now. It decides which variable a register holds.
    now: Cell<(usize, usize)>,
    /// The words for variables in the finished text, with what stays the same about each.
    pub words: RefCell<HashMap<String, String>>,
    /// Where structures and fields stand in the lines.
    pub marks: Vec<RustMark>,
}

impl<'a> Writer<'a> {
    pub fn new(
        program: &'a Program,
        flow: &'a Flow,
        starts: Vec<u64>,
        switches: Vec<&'a [(u32, u32)]>,
        variables: &'a Variables,
        types: &'a Types,
        slot_names: HashMap<i64, String>,
    ) -> Self {
        let mut slots = HashMap::new();
        let mut shows_stack = false;
        let mut note = |place: &Value, size: u8| {
            if let Value::Stack(slot) = place {
                let known = slots.entry(*slot).or_insert(size);
                if *known != size {
                    *known = 0;
                }
            }
        };
        let (mut asked, mut shared) = (HashSet::new(), HashSet::new());
        for &block in flow.order {
            let block = &flow.blocks[block];
            for step in &block.steps {
                if let Action::Set(Variable::Flag(asker), _) = &step.action
                    && !asked.insert(*asker)
                {
                    shared.insert(*asker);
                }
                if let Action::Write { size, place, .. } = &step.action {
                    note(place, *size);
                }
            }
            let steps = block.steps.iter().filter(|step| !moves_stack(step));
            let values = steps.flat_map(|step| values_in(&step.action));
            for value in values.chain(&block.question) {
                value.each(&mut |part| {
                    if let Value::Read { size, place } = part {
                        note(place, *size);
                    }
                    shows_stack |= *part == register(RSP);
                });
            }
        }
        Writer {
            program,
            blocks: &flow.blocks,
            ways: flow.ways,
            starts,
            switches,
            slots,
            shared,
            shows_stack,
            is_part: false,
            has_open_result: false,
            around: Vec::new(),
            lines: Vec::new(),
            depth: 0,
            variables,
            types,
            slot_names,
            now: Cell::new((0, 0)),
            words: RefCell::default(),
            marks: Vec::new(),
        }
    }

    fn register_name(&self, place: u8, size: u8) -> String {
        register_name(self.program.has_arm_code(), place, size)
    }

    /// The word for what a register holds before the present step, or after it.
    fn variable(&self, place: u8, size: u8, is_written: bool) -> (String, u8) {
        let key = self.now.get();
        let variable = match is_written {
            true => self.variables.written(key, place),
            false => self.variables.read(key, place),
        };
        self.word_for(variable, place, size, is_written)
    }

    fn word_for(
        &self,
        variable: Option<u32>,
        place: u8,
        size: u8,
        is_written: bool,
    ) -> (String, u8) {
        let Some(label) = variable.and_then(|variable| self.variables.label_of(variable)) else {
            return (self.register_name(place, size), WHOLE);
        };
        let place = label.place;
        let word = match &label.name {
            Some(name) => name.clone(),
            None if label.number > 1 && !label.is_fixed => {
                format!("{}_{}", self.register_name(place, size), label.number)
            }
            None => self.register_name(place, size),
        };
        if !label.is_fixed {
            let mut words = self.words.borrow_mut();
            words.insert(word.clone(), label.id.clone());
        }
        if label.name.is_some() && !is_written && place < XMM0 && size < label.size {
            return (format!("{word} as {}", unsigned(size)), CAST);
        }
        (word, WHOLE)
    }

    /// The word for a part of a register that is written.
    fn written_part(&self, place: u8, shift: u8, size: u8) -> String {
        let whole = self.register_name(place, size);
        let part = match self.program.has_arm_code() {
            true => whole.clone(),
            false => part_name(place, shift, size),
        };
        let word = self.variable(place, size, true).0;
        match word.strip_prefix(&whole) {
            Some(number) => format!("{part}{number}"),
            None if place >= XMM0 => word,
            None => format!("{word}_{part}"),
        }
    }

    /// Whether a named variable is longer than what a step writes into it.
    fn is_longer(&self, place: u8, size: u8) -> bool {
        let variable = self.variables.written(self.now.get(), place);
        let label = variable.and_then(|variable| self.variables.label_of(variable));
        place < XMM0 && label.is_some_and(|label| label.name.is_some() && size < label.size)
    }

    pub fn add(&mut self, text: impl Into<String>) {
        self.add_line(text.into(), None);
    }

    /// Adds a line, and notes which of its words have a sign behind them.
    fn add_line(&mut self, text: String, address: Option<u32>) {
        let mut shown = String::with_capacity(text.len());
        for letter in text.chars() {
            if !is_sign(letter) {
                shown.push(letter);
                continue;
            }
            let is_part = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
            let word = &shown[shown.trim_end_matches(is_part).len()..];
            if let Some((id, is_known)) = self.types.id_of(letter, word) {
                let before = &shown[..shown.len() - word.len()];
                self.marks.push(RustMark {
                    line: self.lines.len(),
                    at: before.encode_utf16().count(),
                    word: word.to_string(),
                    id,
                    is_known,
                });
            }
        }
        self.lines.push(RustLine {
            depth: self.depth,
            text: shown,
            address,
        });
    }

    /// The structures that the function uses, and which variables hold the address of one.
    pub fn write_structures(&mut self) {
        for structure in self.types.structures() {
            let word = self.program.header.kind.address_size() as u8;
            let variables = structure.variables.iter().filter_map(|&variable| {
                let label = self.variables.label_of(variable)?;
                Some(self.word_for(Some(variable), label.place, word, true).0)
            });
            let slots = structure.slots.iter();
            let slots = slots.filter(|slot| self.slots.contains_key(slot));
            let mut holders: Vec<String> = variables
                .chain(slots.map(|&slot| self.slot_name(slot)))
                .collect();
            if holders.len() > MOST_HOLDERS {
                holders.truncate(MOST_HOLDERS);
                holders.push("...".to_string());
            }
            let note = match holders.is_empty() {
                true => String::new(),
                false => format!(" // {}", holders.join(", ")),
            };
            let name = structure.name;
            let fields = structure.fields.join(", ");
            let length = fields.chars().filter(|&letter| !is_sign(letter)).count();
            if length <= LONGEST_STRUCTURE {
                self.add(format!("struct {name} {{ {fields} }}{note}"));
                continue;
            }
            self.add(format!("struct {name} {{{note}"));
            self.depth += 1;
            for field in structure.fields {
                self.add(format!("{field},"));
            }
            self.depth -= 1;
            self.add("}");
        }
    }

    /// An argument in a register, with its type.
    fn argument(&self, place: u8) -> String {
        let variable = self.variables.first(place);
        let label = variable.and_then(|variable| self.variables.label_of(variable));
        let word = self.program.header.kind.address_size() as u8;
        if place >= XMM0 {
            let name = self.word_for(variable, place, 8, true).0;
            return match variable {
                Some(variable) => format!("{name}: {}", self.types.of_decimal(variable)),
                None => name,
            };
        }
        // As it is called below, where often only a part of it is used.
        let size = label.map_or(word, |label| label.size);
        let size = if size == 0 { word } else { size.min(word) };
        let name = self.word_for(variable, place, size, true).0;
        let known = variable.and_then(|variable| self.types.of_variable(variable));
        format!("{name}: {}", known.unwrap_or_else(|| unsigned(size)))
    }

    /// What the function gives back. Nothing if that is not known.
    fn result_type(&self, order: &[usize]) -> Option<String> {
        if self.has_open_result {
            return None;
        }
        let word = self.program.header.kind.address_size() as u8;
        let (mut size, mut is_mixed) = (0, false);
        let mut known = BTreeSet::new();
        let mut add = |name: String| {
            known.insert(name);
        };
        for &block in order {
            for (place, step) in self.blocks[block].steps.iter().enumerate() {
                let Action::Return(value) = &step.action else {
                    continue;
                };
                let key = (block, place);
                let steps = &self.blocks[block].steps;
                let before = place.checked_sub(1).map(|before| &steps[before].action);
                // Nobody knows whether the other function gives back something.
                if matches!(before, Some(Action::Call { .. })) && registers_in(value) == 1 << RAX {
                    continue;
                }
                match value {
                    Value::Unknown(_) => return None,
                    Value::Variable(Variable::Register(register)) if is_large(value) => {
                        let variable = self.variables.read(key, *register);
                        let kind = self.types.of_decimal(variable?);
                        if !kind.starts_with('f') {
                            return None;
                        }
                        add(kind.to_string());
                    }
                    value if is_decimal(value) => add(decimal(value.size().min(8))),
                    Value::Number(0) => size = size.max(4),
                    value => match self.types.of_value(value, self.variables, key) {
                        Some(name) => add(name),
                        None => {
                            let least = if matches!(value, Value::Number(_)) {
                                4
                            } else {
                                1
                            };
                            size = size.max(value.size().clamp(least, word));
                            // Numbers that are no address are also given back.
                            is_mixed |= size > 4;
                        }
                    },
                }
            }
        }
        is_mixed |= known.len() > 1;
        match known.pop_first() {
            Some(name) if !is_mixed => Some(name),
            Some(_) => Some(unsigned(word)),
            None => (size > 0).then(|| unsigned(size)),
        }
    }

    /// The first line, with the arguments. `used` are the registers that hold something.
    pub fn write_head(&mut self, name: &str, used: Places, order: &[usize]) {
        let word = self.program.header.kind.address_size() as u8;
        let is_used = |place: u8| used >> place & 1 == 1;
        let rules = rules_for(self.program);
        let places = rules.argument_places(is_used).into_iter();
        let mut arguments: Vec<String> = places.map(|place| self.argument(place)).collect();
        // Some functions of 32-bit programs get their first arguments in these two.
        if word == 4 && !self.is_part {
            let places = [RCX, RDX].into_iter().filter(|&place| is_used(place));
            arguments.extend(places.map(|place| self.argument(place)));
        }
        // There are more of them on the stack.
        let first = rules.first_on_stack;
        let mut slots: Vec<i64> = self.slots.keys().copied().collect();
        slots.retain(|&slot| slot >= first && !self.is_part);
        slots.sort_unstable();
        arguments.extend(slots.into_iter().map(|slot| {
            let size = match self.slots.get(&slot) {
                Some(&size) if size > 0 => size,
                _ => word,
            };
            let known = self.types.of_slot(slot);
            let name = self.slot_name(slot);
            format!(
                "{name}: {}",
                known.unwrap_or_else(|| match size {
                    4 | 8 if self.types.is_decimal_slot(slot) => decimal(size),
                    _ => unsigned(size),
                })
            )
        }));
        let result = self.result_type(order);
        let result = result.map_or_else(String::new, |result| format!(" -> {result}"));
        self.add(format!("fn {name}({}){result} {{", arguments.join(", ")));
    }

    /// Whether nothing is written for a block.
    pub fn is_empty(&self, block: usize) -> bool {
        self.blocks[block]
            .steps
            .iter()
            .enumerate()
            .all(|(place, step)| self.is_hidden((block, place), step))
    }

    /// Where the stack ends is only of interest if something is calculated with it.
    fn is_hidden(&self, key: (usize, usize), step: &Step) -> bool {
        if self.variables.is_same(key, &step.action) {
            return true;
        }
        let is_known = matches!(step.action, Action::Set(_, Value::Stack(_)));
        moves_stack(step) && (!self.shows_stack || is_known)
    }

    fn write_block(&mut self, block: usize) {
        let blocks = self.blocks;
        let steps = &blocks[block].steps;
        let mut place = 0;
        while let Some(step) = steps.get(place) {
            self.now.set((block, place));
            place += 1;
            if self.is_hidden((block, place - 1), step) {
                continue;
            }
            let first = place;
            let mut rest = steps[first..].iter().enumerate();
            let mut next =
                || rest.find(|(later, step)| !self.is_hidden((block, first + later), step));
            let next_step = next();
            let text = match (&step.action, next_step.map(|(_, step)| &step.action)) {
                // The decimal number that a call gives back.
                (Action::Call { .. }, Some(Action::Say { text, result, .. }))
                    if text == FLOAT_RESULT =>
                {
                    let call = self.call(&step.action);
                    let result = result.unwrap_or(FLOAT);
                    place += next_step.map_or(0, |(distance, _)| distance);
                    match next().map(|(_, step)| &step.action) {
                        Some(Action::Return(value)) if *value == register(result) => {
                            place = steps.len();
                            format!("return {call};")
                        }
                        _ => {
                            self.now.set((block, place));
                            place += 1;
                            format!("{} = {call};", self.variable(result, 8, true).0)
                        }
                    }
                }
                (Action::Call { .. }, Some(Action::Return(value)))
                    if [register(RAX), cut(4, register(RAX))].contains(value) =>
                {
                    place = steps.len();
                    format!("return {};", self.call(&step.action))
                }
                (action, _) => self.action(action),
            };
            self.add_line(text, Some(step.address));
        }
        let last = steps.last().map(|step| &step.action);
        if self.ways[block].is_empty() && !matches!(last, Some(Action::Return(_) | Action::Jump(_)))
        {
            self.add("unreachable!(); // the code does not go on here");
        }
    }

    fn question(&self, block: usize, is_opposite: bool) -> String {
        self.now.set((block, QUESTION));
        match self.blocks[block].question.clone() {
            Some(question) if is_opposite => self.text(&opposite(question)),
            Some(question) => self.text(&question),
            None => "unknown()".to_string(),
        }
    }

    /// The text of a question. Inside of another one it can need brackets.
    fn test(&self, test: &Test, level: u8) -> String {
        let (text, own) = match test {
            Test::Is { block, opposite } => {
                let text = self.question(*block, *opposite);
                // Comparing binds stronger than joining, but `if` inside of a question does not.
                let own = if text.starts_with("if ") {
                    LOOSE
                } else {
                    COMPARE
                };
                (text, own)
            }
            Test::And(a, b) => {
                let text = format!("{} && {}", self.test(a, AND), self.test(b, AND));
                (text, AND)
            }
            Test::Or(a, b) => {
                let text = format!("{} || {}", self.test(a, OR), self.test(b, OR));
                (text, OR)
            }
        };
        if own < level && own != COMPARE || own == LOOSE && level != LOOSE {
            return format!("({text})");
        }
        text
    }

    pub fn write_nodes(&mut self, nodes: &[Node]) {
        for node in nodes {
            match node {
                Node::Block(block) => self.write_block(*block),
                Node::If { test, then, other } => {
                    self.add(format!("if {} {{", self.test(test, LOOSE)));
                    self.write_inner(then);
                    self.write_other(other);
                }
                Node::Loop { label, body } => self.write_loop(*label, body),
                Node::Labelled { label, body } => {
                    self.add(format!("'to_{:x}: {{", self.starts[*label]));
                    self.around.push(None);
                    self.write_inner(body);
                    self.around.pop();
                    self.add("}");
                }
                Node::Match { block, cases } => self.write_switch(*block, cases),
                Node::Break(to) => self.add(format!("break 'to_{:x};", self.starts[*to])),
                Node::Continue(to) => self.add(format!("continue{};", self.label(*to))),
                Node::Leave(to) => self.add(format!("break{};", self.label(*to))),
            }
        }
    }

    fn write_switch(&mut self, block: usize, cases: &[(usize, Vec<Node>)]) {
        let numbers = self.switches[block];
        if self.blocks[block].question.is_none() {
            self.add("match target { // chosen by a table; some cases may be missing");
        } else {
            self.add(format!("match {} {{", self.question(block, false)));
        }
        self.depth += 1;
        let base = self.program.header.image_base;
        let mut shown = Vec::new();
        let leads_to = |place: u64| {
            let is_this = move |target: u32| base.wrapping_add(target.into()) == place;
            numbers.iter().filter(move |case| is_this(case.1))
        };
        // The gaps between the real cases lead to one place. That is what `_` is for.
        let gaps = |to: usize| ranges(leads_to(self.starts[to])).len();
        let rest = cases.iter().map(|case| case.0).max_by_key(|&to| gaps(to));
        let rest = rest.filter(|&to| gaps(to) > 2);
        let (last, first): (Vec<_>, Vec<_>) = cases.iter().partition(|case| Some(case.0) == rest);
        for (to, nodes) in first.into_iter().chain(last) {
            let place = self.starts[*to];
            shown.push(place);
            match patterns(leads_to(place)) {
                Some(_) if Some(*to) == rest => self.add("_ => {"),
                Some(pattern) => self.add(format!("{pattern} => {{")),
                None => self.add(format!("_ => {{ // goes to {place:#x}")),
            }
            self.write_inner(nodes);
            self.add("}");
        }
        // Cases in a part of the function that stands somewhere else.
        let mut others: Vec<u32> = numbers.iter().map(|case| case.1).collect();
        others.sort_unstable();
        others.dedup();
        others.retain(|&to| !shown.contains(&base.wrapping_add(to.into())));
        for to in others {
            if let Some(pattern) = patterns(numbers.iter().filter(|case| case.1 == to)) {
                let target = self.target(&Target::Place(to));
                self.add(format!("{pattern} => return {target}(),"));
            }
        }
        self.depth -= 1;
        self.add("}");
    }

    fn write_inner(&mut self, nodes: &[Node]) {
        self.depth += 1;
        self.write_nodes(nodes);
        self.depth -= 1;
    }

    /// `else`, and `else if` without another step to the right.
    fn write_other(&mut self, other: &[Node]) {
        match other {
            [] => self.add("}"),
            [Node::Block(first), Node::If { test, then, other }]
                if *first == test.first() && self.is_empty(*first) =>
            {
                self.add(format!("}} else if {} {{", self.test(test, LOOSE)));
                self.write_inner(then);
                self.write_other(other);
            }
            _ => {
                self.add("} else {");
                self.write_inner(other);
                self.add("}");
            }
        }
    }

    fn write_loop(&mut self, label: usize, body: &[Node]) {
        self.around.push(Some(label));
        let name = if needs_label(body, label, true) {
            format!("'at_{:x}: ", self.starts[label])
        } else {
            String::new()
        };
        match body {
            // A question at the start that can end the loop.
            [
                Node::Block(first),
                Node::If { test, then, other },
                rest @ ..,
            ] if *first == test.first()
                && self.is_empty(*first)
                && other.is_empty()
                && then[..] == [Node::Leave(label)] =>
            {
                let test = self.test(&test.clone().opposite(), LOOSE);
                self.add(format!("{name}while {test} {{"));
                self.write_inner(rest);
            }
            _ => {
                self.add(format!("{name}loop {{"));
                self.write_inner(body);
            }
        }
        self.add("}");
        self.around.pop();
    }

    /// The name of a loop, if it is not the nearest one.
    fn label(&self, to: usize) -> String {
        match self.around.last() {
            Some(Some(nearest)) if *nearest == to => String::new(),
            _ => format!(" 'at_{:x}", self.starts[to]),
        }
    }

    /// For code without a tree: each block says which one is next.
    pub fn write_match(&mut self, order: &[usize]) {
        let Some(&first) = order.first() else { return };
        self.add(format!("let mut next = {:#x};", self.starts[first]));
        self.add("loop {");
        self.depth += 1;
        self.add("match next {");
        self.depth += 1;
        for &block in order {
            self.add(format!("{:#x} => {{", self.starts[block]));
            self.depth += 1;
            self.write_block(block);
            match self.ways[block][..] {
                [] => {}
                [next] => self.add(format!("next = {:#x};", self.starts[next])),
                [yes, no] => self.add(format!(
                    "next = if {} {{ {:#x} }} else {{ {:#x} }};",
                    self.question(block, false),
                    self.starts[yes],
                    self.starts[no]
                )),
                _ if self.switches[block].is_empty() => {
                    self.add("next = target; // chosen by a table");
                }
                _ => {
                    self.add(format!("next = match {} {{", self.question(block, false)));
                    self.depth += 1;
                    let mut targets: Vec<u32> = self.switches[block].iter().map(|c| c.1).collect();
                    targets.sort_unstable();
                    targets.dedup();
                    for to in targets {
                        let cases = self.switches[block].iter().filter(|case| case.1 == to);
                        let place = self.program.header.image_base.wrapping_add(to.into());
                        let pattern = patterns(cases).unwrap_or_default();
                        self.add(format!("{pattern} => {place:#x},"));
                    }
                    self.depth -= 1;
                    self.add("};");
                }
            }
            self.depth -= 1;
            self.add("}");
        }
        self.add("_ => unreachable!(),");
        for _ in 0..2 {
            self.depth -= 1;
            self.add("}");
        }
    }

    fn action(&self, action: &Action) -> String {
        match action {
            Action::Set(Variable::Flag(asker), value) => {
                let start = if self.shared.contains(asker) {
                    ""
                } else {
                    "let "
                };
                format!("{start}is_{asker:x} = {};", self.text(value))
            }
            Action::Set(
                Variable::Register(place),
                Value::Insert {
                    shift,
                    size,
                    whole,
                    value,
                },
            ) if **whole == register(*place) => {
                let name = self.written_part(*place, *shift, *size);
                if holds_decimals(*place) && !is_decimal(value) {
                    return format!("{name} = {};", self.show_decimal(value, *size).0);
                }
                self.set(&name, *size, value, &part_of(*place, *shift, *size))
            }
            Action::Set(Variable::Register(place), value) => {
                let mut size = value.size().max(4);
                let is_zero = *value == Value::Number(0);
                if holds_decimals(*place) && size < 16 && !is_zero && !is_decimal(value) {
                    let name = self.variable(*place, size, true).0;
                    return format!("{name} = {};", self.show_decimal(value, size).0);
                }
                if *place < XMM0 {
                    size = size.min(self.program.header.kind.address_size() as u8);
                }
                let name = self.variable(*place, size, true).0;
                if self.is_longer(*place, size) {
                    return format!("{name} = {};", self.sized(value, size));
                }
                self.set(&name, size, value, &cut(size, register(*place)))
            }
            Action::Write { size, place, value } => {
                let old = read(*size, place.clone());
                match self.slot(place, *size) {
                    Some(name) => self.set(&name, *size, value, &old),
                    None if let Some((name, whole, is_number)) = self.spot(place, *size)
                        && whole == *size =>
                    {
                        match is_number {
                            true if !is_decimal(value) => {
                                format!("{name} = {};", self.show_decimal(value, *size).0)
                            }
                            false if is_decimal(value) => {
                                format!("{name} = {};", self.sized(value, *size))
                            }
                            _ => self.set(&name, *size, value, &old),
                        }
                    }
                    None if is_decimal(value) => format!(
                        "write::<{}>({}, {});",
                        decimal(*size),
                        self.text(place),
                        self.show_decimal(value, *size).0
                    ),
                    None => format!(
                        "write::<{}>({}, {});",
                        unsigned(*size),
                        self.text(place),
                        self.sized(value, *size)
                    ),
                }
            }
            Action::Call { has_result, .. } => match has_result {
                true => {
                    // As long as what is used of it.
                    let written = self.variables.written(self.now.get(), RAX);
                    let label = written.and_then(|written| self.variables.label_of(written));
                    let whole = self.program.header.kind.address_size() as u8;
                    let size = label.map_or(whole, |label| label.size.clamp(1, whole));
                    let result = self.variable(RAX, size, true).0;
                    format!("{result} = {};", self.call(action))
                }
                false => format!("{};", self.call(action)),
            },
            Action::Push(value) => format!("push({});", self.text(value)),
            Action::Pop(place) => format!("{} = pop();", self.variable(*place, 4, true).0),
            // The function gives back nothing.
            Action::Return(Value::Unknown(_)) => "return;".to_string(),
            Action::Return(value) if is_large(value) || is_decimal(value) => {
                format!(
                    "return {};",
                    self.show_decimal(value, value.size().min(8)).0
                )
            }
            Action::Return(value) => format!("return {};", self.text(value)),
            Action::LeaveIf(question, target) => {
                format!(
                    "if {} {{ return {}(); }}",
                    self.text(question),
                    self.target(target)
                )
            }
            Action::Jump(value) => format!("let target = {};", self.text(value)),
            Action::Do {
                name,
                size,
                values,
                result,
            } => {
                let values: Vec<String> = values.iter().map(|value| self.text(value)).collect();
                let kind = match size {
                    0 => String::new(),
                    _ => format!("::<{}>", unsigned(*size)),
                };
                let result =
                    result.map(|place| format!("{} = ", self.variable(place, *size, true).0));
                let result = result.unwrap_or_default();
                format!("{result}{name}{kind}({});", values.join(", "))
            }
            Action::Say {
                text,
                size,
                values,
                result,
                ..
            } => {
                let text = self.fill(text, values);
                match result {
                    Some(place) => {
                        format!("{} = {text};", self.variable(*place, *size, true).0)
                    }
                    None => format!("{text};"),
                }
            }
            Action::Raw { text, .. } => format!("asm!({text:?});"),
        }
    }

    /// Writes the values into the places of a text, such as `{0}`.
    fn fill(&self, text: &str, values: &[Value]) -> String {
        let mut filled = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('{') {
            let Some((place, after)) = after.split_once('}') else {
                break;
            };
            filled.push_str(before);
            rest = after;
            let number = place.trim_start_matches(|letter: char| letter.is_ascii_alphabetic());
            let kind = &place[..place.len() - number.len()];
            let Some(value) = number.parse().ok().and_then(|n: usize| values.get(n)) else {
                continue;
            };
            // `f32x4(read::<u128>(place))` is shorter as `read::<f32x4>(place)`.
            let is_inside = filled.ends_with(['(', ',']) || filled.ends_with(", ");
            let is_end = after.starts_with([')', ',']);
            if let Value::Read { size, place } = value
                && kind.is_empty()
                && before.ends_with('(')
                && after.starts_with(')')
                && self.slot(place, *size).is_none()
                && self.spot(place, *size).is_none()
            {
                let word = before[..before.len() - 1].rfind(|l: char| !l.is_ascii_alphanumeric());
                let word = &before[word.map_or(0, |place| place + 1)..before.len() - 1];
                if word.contains('x') && word.starts_with(['f', 'i', 'u']) {
                    filled.truncate(filled.len() - word.len() - 1);
                    filled.push_str(&format!("read::<{word}>({}", self.text(place)));
                    continue;
                }
            }
            let level = if is_inside && is_end { LOOSE } else { UNARY };
            filled.push_str(&match (kind, value) {
                // Half of a register with several numbers.
                ("d", Value::Cut { size, value })
                    if let Value::Variable(Variable::Register(place)) = **value =>
                {
                    self.variable(place, *size, false).0
                }
                ("y", Value::Variable(Variable::Register(place))) => {
                    self.variable(*place, 32, false).0
                }
                ("f", _) => self.decimal_within(value, 8, level),
                ("s", _) => self.decimal_within(value, 4, level),
                _ => self.within(value, level),
            });
        }
        filled.push_str(rest);
        filled
    }

    /// `name = value;`, or `name += value;` if the old value is part of it.
    fn set(&self, name: &str, size: u8, value: &Value, old: &Value) -> String {
        if is_decimal(value) {
            return match value {
                Value::Pair {
                    operation, a, b, ..
                } if **a == *old
                    && operation.is_decimal()
                    && let Some((sign, _)) = sign_of(*operation) =>
                {
                    format!("{name} {sign}= {};", self.show_decimal(b, size).0)
                }
                _ => format!("{name} = {};", self.show_decimal(value, size).0),
            };
        }
        if let Value::Pair {
            operation,
            size: inner,
            a,
            b,
        } = value
            && **a == *old
            && *inner == size
            && !operation.is_signed()
            && let Some((sign, _)) = sign_of(*operation)
            && !operation.is_question()
        {
            return match **b {
                Value::Number(number) if *operation == Operation::Add && is_minus(size, number) => {
                    let number = number.wrapping_neg() & mask(size);
                    format!("{name} -= {};", number_text(number))
                }
                _ => format!("{name} {sign}= {};", self.sized(b, size)),
            };
        }
        format!("{name} = {};", self.sized(value, size))
    }

    /// A value with a cast if it is shorter than its place.
    fn sized(&self, value: &Value, size: u8) -> String {
        self.operand(value, size, LOOSE)
    }

    fn target(&self, target: &Target) -> String {
        match target {
            Target::Place(address) => match self.program.name_of(*address) {
                Some(name) => as_name(&name),
                None => {
                    let base = self.program.header.image_base;
                    format!("call({:#x})", base.wrapping_add((*address).into()))
                }
            },
            Target::Value(value) => format!("call({})", self.text(value)),
        }
    }

    fn call(&self, action: &Action) -> String {
        let Action::Call {
            target, arguments, ..
        } = action
        else {
            return String::new();
        };
        let arguments: Vec<String> = arguments.iter().map(|value| self.text(value)).collect();
        // Functions in other libraries are called through a place that holds their address.
        let name = match target {
            Target::Value(Value::Read { place, .. }) => match **place {
                Value::Number(place) => self.name_at(place),
                _ => None,
            },
            _ => None,
        };
        let name = name.unwrap_or_else(|| self.target(target));
        format!("{name}({})", arguments.join(", "))
    }

    fn address_of(&self, number: u64) -> Option<u32> {
        let address = number.checked_sub(self.program.header.image_base)?;
        let address = u32::try_from(address).ok()?;
        self.program.layout.position_of(address).map(|_| address)
    }

    fn name_at(&self, number: u64) -> Option<String> {
        let address = self.address_of(number)?;
        self.program.name_of(address).map(|name| as_name(&name))
    }

    /// A number, or the name or text that stands at this address.
    fn number(&self, number: u64) -> String {
        if let Some(name) = self.name_at(number) {
            return name;
        }
        let text = self.address_of(number).and_then(|address| {
            let text = self.program.text_at(address)?;
            // An address in the middle of a text is more likely something else.
            let position = self.program.layout.position_of(address)?;
            (text.position as usize == position)
                .then(|| text.read(&self.program.bytes, LONGEST_TEXT))
        });
        match text {
            Some(text) => format!("{text:?}"),
            None => number_text(number),
        }
    }

    /// The name of a place on the stack, if it is always used with the same size.
    fn slot(&self, place: &Value, size: u8) -> Option<String> {
        match place {
            Value::Stack(slot) if self.slots.get(slot) == Some(&size) => {
                Some(self.slot_name(*slot))
            }
            _ => None,
        }
    }

    /// A field of a structure or an item of a list: its text, how many bytes it has, and whether it
    /// is a decimal number. `size`: how many bytes of it are wanted, and it has at least these.
    fn spot(&self, place: &Value, size: u8) -> Option<(String, u8, bool)> {
        let key = self.now.get();
        let spot = self.types.spot(place, size, self.variables, key)?;
        let field = &spot.field;
        if field.size < size {
            return None;
        }
        let base = self.within(spot.base, WHOLE);
        let text = match spot.what {
            What::Field => format!("{base}.{}", field.name),
            What::Item { index, more } => {
                let steps = number_text(more.unsigned_abs());
                let index = match (index, more) {
                    // Nothing stands before the first one.
                    (None, ..0) => return None,
                    (None, _) => steps,
                    (Some(index), 0) => self.text(index),
                    (Some(index), 1..) => format!("{} + {steps}", self.within(index, 6)),
                    (Some(index), _) => format!("{} - {steps}", self.within(index, 6)),
                };
                format!("{base}[{index}]")
            }
        };
        Some((text, field.size, field.is_decimal))
    }

    /// What is read there, as a number without a point.
    fn show_spot(&self, place: &Value, size: u8) -> Option<(String, u8)> {
        let (text, whole, is_number) = self.spot(place, size)?;
        let text = match is_number {
            true => format!("{text}.to_bits()"),
            false => text,
        };
        Some(match whole > size {
            true => (format!("{text} as {}", unsigned(size)), CAST),
            false => (text, WHOLE),
        })
    }

    fn slot_name(&self, slot: i64) -> String {
        let id = slot_id(slot, self.is_part);
        let word = self.slot_names.get(&slot).unwrap_or(&id).clone();
        self.words.borrow_mut().insert(word.clone(), id);
        word
    }

    pub fn text(&self, value: &Value) -> String {
        self.show(value).0
    }

    /// The text of a value, and how strongly its parts belong together.
    fn show(&self, value: &Value) -> (String, u8) {
        match value {
            Value::Number(number) => (self.number(*number), WHOLE),
            Value::Variable(Variable::Register(place)) => {
                self.variable(*place, value.size(), false)
            }
            Value::Variable(Variable::Flag(asker)) => (format!("is_{asker:x}"), WHOLE),
            Value::Convert {
                how: Conversion::ToNearest,
                from,
                to,
                value,
            } => {
                let value = self.decimal_within(value, *from, LOOSE);
                let text = format!("round_to_i{}({value}) as {}", bits(*to), unsigned(*to));
                (text, CAST)
            }
            Value::Convert {
                how: Conversion::ToWhole,
                from,
                to,
                value,
            } => {
                let value = self.decimal_within(value, *from, CAST);
                let text = format!("{value} as i{} as {}", bits(*to), unsigned(*to));
                (text, CAST)
            }
            _ if is_decimal(value) => {
                let value = self.decimal_within(value, value.size(), WHOLE);
                (format!("{value}.to_bits()"), WHOLE)
            }
            Value::Unknown(text) => (text.clone(), WHOLE),
            Value::Stack(slot) => (format!("&{}", self.slot_name(*slot)), UNARY),
            Value::Read { size, place } => match self.slot(place, *size) {
                Some(name) => (name, WHOLE),
                None => self.show_spot(place, *size).unwrap_or_else(|| {
                    let kind = unsigned(*size);
                    (format!("read::<{kind}>({})", self.text(place)), WHOLE)
                }),
            },
            Value::Cut { size, value } => match **value {
                Value::Variable(Variable::Register(place)) => match (XMM0..FS).contains(&place) {
                    true => {
                        let word = self.variable(place, *size, false).0;
                        (format!("{word}.to_bits()"), WHOLE)
                    }
                    false => self.variable(place, *size, false),
                },
                _ => (
                    format!("{} as {}", self.within(value, CAST), unsigned(*size)),
                    CAST,
                ),
            },
            Value::Signed { from, to, value } => {
                let value = self.within(&cut(*from, (**value).clone()), CAST);
                (
                    format!("{value} as i{} as {}", bits(*from), unsigned(*to)),
                    CAST,
                )
            }
            Value::Insert {
                shift,
                size,
                whole,
                value,
            } => {
                let hole = mask(*size) << shift;
                let level = sign_of(Operation::Or).map_or(LOOSE, |(_, level)| level);
                let value = match shift {
                    0 => self.within(value, level + 1),
                    _ => format!("{} << {shift}", self.within(value, WHOLE)),
                };
                let text = format!("{} & !{hole:#x} | {value}", self.within(whole, WHOLE));
                (text, level)
            }
            Value::Choose(parts) => {
                let [question, yes, no] = &**parts;
                let size = value.size();
                let text = format!(
                    "if {} {{ {} }} else {{ {} }}",
                    self.text(question),
                    self.sized(yes, size),
                    self.sized(no, size)
                );
                (text, LOOSE)
            }
            Value::Pair {
                operation,
                size,
                a,
                b,
            } => self.pair(*operation, *size, a, b),
            // All of them are decimal numbers.
            Value::Decimal { .. } | Value::Convert { .. } => (String::new(), WHOLE),
        }
    }

    /// The text of a value whose bits are an `f32` or `f64`, as this number.
    fn show_decimal(&self, value: &Value, size: u8) -> (String, u8) {
        match value {
            Value::Number(bits) | Value::Decimal { bits, .. } => decimal_text(*bits, size),
            Value::Variable(Variable::Register(place)) if holds_decimals(*place) => {
                self.variable(*place, size, false)
            }
            Value::Cut { value: inner, .. } if is_large(inner) => self.show_decimal(inner, size),
            Value::Read { size, place } => match self.slot(place, *size) {
                Some(name) => (name, WHOLE),
                None => match self.spot(place, *size) {
                    Some((name, whole, true)) if whole == *size => (name, WHOLE),
                    Some(_) => self.show_bits(value, *size),
                    None => (
                        format!("read::<{}>({})", decimal(*size), self.text(place)),
                        WHOLE,
                    ),
                },
            },
            Value::Convert {
                how, from, value, ..
            } => match how {
                Conversion::FromWhole => {
                    let value = self.signed(value, *from, LOOSE);
                    (format!("{value} as {}", decimal(size)), CAST)
                }
                Conversion::Length => {
                    let value = self.decimal_within(value, *from, CAST);
                    (format!("{value} as {}", decimal(size)), CAST)
                }
                Conversion::Root => {
                    let value = self.decimal_within(value, *from, WHOLE);
                    (format!("{value}.sqrt()"), WHOLE)
                }
                Conversion::ToWhole | Conversion::ToNearest => self.show_bits(value, size),
            },
            Value::Pair {
                operation, a, b, ..
            } if operation.is_decimal() && !operation.is_question() => {
                let (sign, level) = sign_of(*operation).unwrap_or_default();
                // Another order would round in another way.
                let (a, b) = (
                    self.decimal_within(a, size, level),
                    self.decimal_within(b, size, level + 1),
                );
                (format!("{a} {sign} {b}"), level)
            }
            Value::Pair {
                operation,
                size: own,
                a,
                b,
            } if changes_sign(*operation, *own, b) => match operation {
                Operation::Xor => (format!("-{}", self.decimal_within(a, size, UNARY)), UNARY),
                _ => {
                    let value = self.decimal_within(a, size, WHOLE);
                    (format!("{value}.abs()"), WHOLE)
                }
            },
            Value::Choose(parts) => {
                let [question, yes, no] = &**parts;
                let text = format!(
                    "if {} {{ {} }} else {{ {} }}",
                    self.text(question),
                    self.show_decimal(yes, size).0,
                    self.show_decimal(no, size).0
                );
                (text, LOOSE)
            }
            _ => self.show_bits(value, size),
        }
    }

    /// Something else that is used as a decimal number.
    fn show_bits(&self, value: &Value, size: u8) -> (String, u8) {
        let text = self.sized(value, size);
        (format!("{}::from_bits({text})", decimal(size)), WHOLE)
    }

    fn decimal_within(&self, value: &Value, size: u8, level: u8) -> String {
        let (text, own) = self.show_decimal(value, size);
        if own < level {
            format!("({text})")
        } else {
            text
        }
    }

    fn decimal_question(&self, operation: Operation, size: u8, a: &Value, b: &Value) -> String {
        let Some((sign, level)) = sign_of(operation) else {
            let is_nan = |value| format!("{}.is_nan()", self.decimal_within(value, size, WHOLE));
            let is_number = |value: &Value| matches!(value, Value::Decimal { .. });
            return match a == b || is_number(b) {
                true => is_nan(a),
                false if is_number(a) => is_nan(b),
                false => format!("({} || {})", is_nan(a), is_nan(b)),
            };
        };
        let mut first = self.decimal_within(a, size, level + 1);
        // `a as f64 < b` would be read as the start of a type.
        if sign.starts_with('<') && first.contains(" as ") && !first.ends_with(')') {
            first = format!("({first})");
        }
        format!("{first} {sign} {}", self.decimal_within(b, size, level + 1))
    }

    fn pair(&self, operation: Operation, size: u8, a: &Value, b: &Value) -> (String, u8) {
        if operation.is_decimal() {
            let text = self.decimal_question(operation, size, a, b);
            let level = if operation == Operation::DecimalNone {
                WHOLE
            } else {
                COMPARE
            };
            return (text, level);
        }
        // A question whose answer must be `no`.
        if operation == Operation::Equal && a.is_question() && *b == Value::Number(0) {
            return (format!("!{}", self.within(a, UNARY)), UNARY);
        }
        // `!x` and `-x`
        match (operation, a, b) {
            (Operation::Xor, _, Value::Number(number)) if *number == mask(size) => {
                return (format!("!{}", self.operand(a, size, UNARY)), UNARY);
            }
            (Operation::Subtract, Value::Number(0), _) => {
                return (format!("0 - {}", self.operand(b, size, 7)), 6);
            }
            _ => {}
        }
        let Some((sign, level)) = sign_of(operation) else {
            return (self.call_operation(operation, size, a, b), WHOLE);
        };
        if operation.is_signed() {
            let second = match operation {
                Operation::SignedShiftRight => self.within(b, level + 1),
                _ => self.signed(b, size, level + 1),
            };
            let mut first = self.signed(a, size, level);
            // `a as i32 < b` would be read as the start of a type.
            if matches!(sign, "<" | "<=") {
                first = format!("({first})");
            }
            let text = format!("{first} {sign} {second}");
            return match operation.is_question() {
                true => (text, level),
                false => (format!("({text}) as {}", unsigned(size)), CAST),
            };
        }
        if let (Operation::Add, Value::Number(number)) = (operation, b)
            && is_minus(size, *number)
        {
            let number = number.wrapping_neg() & mask(size);
            return (
                format!("{} - {}", self.operand(a, size, level), number_text(number)),
                level,
            );
        }
        let mut first = self.operand(a, size, level);
        if sign.starts_with('<') && first.contains(" as ") && !first.ends_with(')') {
            first = format!("({first})");
        }
        // Where the order counts, the second part needs brackets for the same sign too.
        (
            format!("{first} {sign} {}", self.operand(b, size, level + 1)),
            level,
        )
    }

    /// Operations that have a name and no sign.
    fn call_operation(&self, operation: Operation, size: u8, a: &Value, b: &Value) -> String {
        match operation {
            Operation::RotateLeft => {
                format!(
                    "{}.rotate_left({})",
                    self.operand(a, size, WHOLE),
                    self.text(b)
                )
            }
            Operation::RotateRight => {
                format!(
                    "{}.rotate_right({})",
                    self.operand(a, size, WHOLE),
                    self.text(b)
                )
            }
            Operation::AddOverflows | Operation::SubtractOverflows => {
                let name = match operation {
                    Operation::AddOverflows => "add",
                    _ => "sub",
                };
                let a = match a {
                    Value::Number(_) => format!("{}_i{}", self.signed(a, size, LOOSE), bits(size)),
                    _ => self.signed(a, size, WHOLE),
                };
                format!("{a}.overflowing_{name}({}).1", self.signed(b, size, LOOSE))
            }
            Operation::SignedMultiplyHigh => {
                let (a, b) = (self.signed(a, size, LOOSE), self.signed(b, size, LOOSE));
                format!("signed_multiply_high({a}, {b})")
            }
            _ => {
                let (a, b) = (self.operand(a, size, LOOSE), self.operand(b, size, LOOSE));
                format!("multiply_high({a}, {b})")
            }
        }
    }

    fn signed(&self, value: &Value, size: u8, level: u8) -> String {
        match value {
            Value::Number(number) => {
                let number = signed(size, *number);
                let text = number_text(number.unsigned_abs());
                if number < 0 { format!("-{text}") } else { text }
            }
            _ => {
                let text = format!("{} as i{}", self.within(value, CAST), bits(size));
                if level > CAST {
                    format!("({text})")
                } else {
                    text
                }
            }
        }
    }

    /// Part of a calculation with values of `size` bytes.
    fn operand(&self, value: &Value, size: u8, level: u8) -> String {
        let is_known = matches!(
            value,
            Value::Number(_) | Value::Unknown(_) | Value::Stack(_)
        );
        if is_known || value.size() == size {
            return self.within(value, level);
        }
        let text = format!("{} as {}", self.within(value, CAST), unsigned(size));
        if level > CAST {
            format!("({text})")
        } else {
            text
        }
    }

    fn within(&self, value: &Value, level: u8) -> String {
        let (text, own) = self.show(value);
        if own < level {
            format!("({text})")
        } else {
            text
        }
    }
}

/// The numbers of one case, such as `1 | 4..=7`. Nothing if there are none.
fn patterns<'a>(cases: impl Iterator<Item = &'a (u32, u32)>) -> Option<String> {
    let text = |number: u32| number_text(number.into());
    let ranges = ranges(cases);
    let parts = ranges.iter().map(|&(first, last)| match last - first {
        0 => text(first),
        1 => format!("{} | {}", text(first), text(last)),
        _ => format!("{}..={}", text(first), text(last)),
    });
    let parts: Vec<String> = parts.collect();
    (!parts.is_empty()).then(|| parts.join(" | "))
}

/// Numbers that follow each other, as the first and the last one.
fn ranges<'a>(cases: impl Iterator<Item = &'a (u32, u32)>) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for &(number, _) in cases {
        match ranges.last_mut() {
            Some((_, last)) if *last + 1 == number => *last = number,
            _ => ranges.push((number, number)),
        }
    }
    ranges
}

fn moves_stack(step: &Step) -> bool {
    matches!(step.action, Action::Set(Variable::Register(RSP), _))
}

/// Whether a loop is left or started again from inside of another one.
fn needs_label(nodes: &[Node], label: usize, is_nearest: bool) -> bool {
    nodes.iter().any(|node| match node {
        Node::Continue(to) | Node::Leave(to) => *to == label && !is_nearest,
        Node::If { then, other, .. } => {
            needs_label(then, label, is_nearest) || needs_label(other, label, is_nearest)
        }
        Node::Match { cases, .. } => {
            let mut cases = cases.iter();
            cases.any(|(_, nodes)| needs_label(nodes, label, is_nearest))
        }
        Node::Loop { body, .. } | Node::Labelled { body, .. } => {
            has(body, &Node::Continue(label)) || has(body, &Node::Leave(label))
        }
        Node::Block(_) | Node::Break(_) => false,
    })
}

/// The sign of an operation, and how strongly it binds.
fn sign_of(operation: Operation) -> Option<(&'static str, u8)> {
    use Operation as Op;
    Some(match operation {
        Op::Multiply => ("*", 7),
        Op::Divide | Op::SignedDivide => ("/", 7),
        Op::Remainder | Op::SignedRemainder => ("%", 7),
        Op::Add => ("+", 6),
        Op::Subtract => ("-", 6),
        Op::ShiftLeft => ("<<", 5),
        Op::ShiftRight | Op::SignedShiftRight => (">>", 5),
        Op::And => ("&", 4),
        Op::Xor => ("^", 3),
        Op::Or => ("|", 2),
        Op::Equal => ("==", COMPARE),
        Op::NotEqual => ("!=", COMPARE),
        Op::Less | Op::SignedLess => ("<", COMPARE),
        Op::LessEqual | Op::SignedLessEqual => ("<=", COMPARE),
        Op::Greater | Op::SignedGreater => (">", COMPARE),
        Op::GreaterEqual | Op::SignedGreaterEqual => (">=", COMPARE),
        Op::DecimalAdd => ("+", 6),
        Op::DecimalSubtract => ("-", 6),
        Op::DecimalMultiply => ("*", 7),
        Op::DecimalDivide => ("/", 7),
        Op::DecimalEqual => ("==", COMPARE),
        Op::DecimalNotEqual => ("!=", COMPARE),
        Op::DecimalLess => ("<", COMPARE),
        Op::DecimalGreater => (">", COMPARE),
        Op::DecimalGreaterEqual => (">=", COMPARE),
        Op::DecimalNone => return None,
        Op::RotateLeft | Op::RotateRight => return None,
        Op::MultiplyHigh | Op::SignedMultiplyHigh => return None,
        Op::AddOverflows | Op::SubtractOverflows => return None,
    })
}

/// One of the registers `xmm0` to `xmm15`.
fn is_large(value: &Value) -> bool {
    matches!(value, Value::Variable(Variable::Register(place)) if (XMM0..FS).contains(place))
}

/// The value is the result of a calculation with decimal numbers, or stands where these do.
pub fn is_decimal(value: &Value) -> bool {
    match value {
        Value::Decimal { .. } => true,
        Value::Convert { how, .. } => !matches!(how, Conversion::ToWhole | Conversion::ToNearest),
        Value::Variable(Variable::Register(place)) => is_float_place(*place),
        Value::Pair {
            operation,
            a,
            b,
            size,
            ..
        } => {
            operation.is_decimal() && !operation.is_question()
                || changes_sign(*operation, *size, b) && is_decimal(a)
        }
        Value::Cut { size: 4 | 8, value } => is_large(value),
        Value::Choose(parts) => is_decimal(&parts[1]) || is_decimal(&parts[2]),
        _ => false,
    }
}

/// Turns the sign around, or takes it away. The first bit of a decimal number is its sign.
fn changes_sign(operation: Operation, size: u8, by: &Value) -> bool {
    let without_sign = mask(size) / 2;
    match operation {
        Operation::Xor => *by == Value::Number(without_sign + 1),
        Operation::And => *by == Value::Number(without_sign),
        _ => false,
    }
}

fn decimal(size: u8) -> String {
    format!("f{}", bits(size))
}

fn decimal_text(number: u64, size: u8) -> (String, u8) {
    let (text, value) = match size {
        4 => {
            let number = f32::from_bits(number as u32);
            (format!("{number:?}"), f64::from(number))
        }
        _ => {
            let number = f64::from_bits(number);
            (format!("{number:?}"), number)
        }
    };
    let text = match value {
        _ if value.is_nan() => format!("{}::NAN", decimal(size)),
        _ if value.is_infinite() && value > 0.0 => format!("{}::INFINITY", decimal(size)),
        _ if value.is_infinite() => format!("{}::NEG_INFINITY", decimal(size)),
        _ => text,
    };
    let level = if text.starts_with('-') { UNARY } else { WHOLE };
    (text, level)
}

fn bits(size: u8) -> u32 {
    u32::from(size) * 8
}

fn unsigned(size: u8) -> String {
    format!("u{}", bits(size))
}

/// A small step back, written as a large number.
fn is_minus(size: u8, number: u64) -> bool {
    (-0x10000..0).contains(&signed(size, number))
}

fn number_text(number: u64) -> String {
    if number < 10 {
        number.to_string()
    } else {
        format!("{number:#x}")
    }
}

/// What a place on the stack is called without a better name.
pub fn slot_id(slot: i64, is_part: bool) -> String {
    match slot {
        ..0 => format!("local_{:x}", slot.unsigned_abs()),
        _ if is_part => format!("stack_{slot:x}"),
        _ => format!("arg_{slot:x}"),
    }
}

/// The part of a register that an instruction writes.
fn part_of(place: u8, shift: u8, size: u8) -> Value {
    let whole = pair(
        Operation::ShiftRight,
        8,
        register(place),
        Value::Number(shift.into()),
    );
    cut(size, whole)
}

fn part_name(place: u8, shift: u8, size: u8) -> String {
    match (shift, NAMES.get(place as usize)) {
        (8, Some(name)) => format!("{}h", &name[1..2]),
        _ => register_name(false, place, size),
    }
}

/// The name of the lowest bytes of a register.
pub fn register_name(is_arm: bool, place: u8, size: u8) -> String {
    if is_arm {
        return arm_name(place, size);
    }
    let Some(name) = NAMES.get(place as usize) else {
        return match place {
            FS | GS => SEGMENTS[(place - FS) as usize].to_string(),
            FLOAT..SPARE => format!("float_{}", place - FLOAT + 1),
            SPARE => "float_0".to_string(),
            MM0..FLOAT_FLAGS => format!("mm{}", place - MM0),
            FLOAT_FLAGS => "float_flags".to_string(),
            _ if size == 32 => format!("ymm{}", place.saturating_sub(XMM0)),
            _ => format!("xmm{}", place.saturating_sub(XMM0)),
        };
    };
    match (size, place) {
        (8, _) => name.to_string(),
        (4, 8..) => format!("{name}d"),
        (2, 8..) => format!("{name}w"),
        (1, 8..) => format!("{name}b"),
        (4, _) => format!("e{}", &name[1..]),
        (2, _) => name[1..].to_string(),
        // `al`, but `sil`
        (1, 0..4) => format!("{}l", &name[1..2]),
        (1, _) => format!("{}l", &name[1..]),
        _ => name.to_string(),
    }
}

fn arm_name(place: u8, size: u8) -> String {
    let letter = match (place, size) {
        (RSP, _) => return "sp".to_string(),
        (FS.., _) => return "tpidr_el0".to_string(),
        (0..XMM0, 8..) => 'x',
        (0..XMM0, _) => 'w',
        (_, 8) => 'd',
        (_, 4) => 's',
        (_, 2) => 'h',
        (_, 1) => 'b',
        _ => 'v',
    };
    let number = match place {
        0..XMM0 => (0..31)
            .find(|&number| arm_place(number) == place)
            .unwrap_or(31),
        place => place - XMM0,
    };
    format!("{letter}{number}")
}
