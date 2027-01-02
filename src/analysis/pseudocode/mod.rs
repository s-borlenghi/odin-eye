//! Writes a function as Rust, by fixed rules and without AI: a small decompiler.
//!
//! 1. `lift` translates each instruction into a calculation (`value`).
//! 2. `flow` puts calculations together and removes what nobody uses.
//! 3. `structure` turns the jumps into `if`, `loop` and `match`.
//! 4. `types` finds structures and lists.
//! 5. `write` makes the text.
//!
//! Types and the arguments of calls are guesses. What cannot be translated is shown
//! as `asm!`, so nothing is left out silently.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

mod calls;
mod divide;
mod flow;
pub mod known;
mod lift;
mod structure;
mod types;
mod value;
mod variables;
mod write;

pub use calls::arguments::count_arguments;
pub use calls::names::{Names, names_of};
use flow::Flow;
use flow::ends::{is_short_end, split_ends};
use flow::entries::split_entries;
use flow::protection::remove_checks;
use known::Known;
use lift::{Action, has_register_arguments, lift, rules_for};
use structure::{Ways, build, labels_in, reached, skip_empty};
use types::{Origin, Seen, Types};
use value::{PLACES, Value};
use variables::Variables;
use write::{Writer, register_name, slot_id};

use super::{Block, Function, Listing, Program, list_function};
use crate::pe::Format;

/// The tree is built by functions that call themselves, and each call takes memory.
const MOST_BLOCKS: usize = 500;
const MOST_NAMED_BLOCKS: usize = 20;
/// How often a function is written again to need fewer labels.
const MOST_ROUNDS: usize = 3;
/// In longer functions the arguments are not counted for those that call them.
const LONGEST_COUNTED: u32 = 20_000;

#[derive(Debug, PartialEq)]
pub struct RustLine {
    /// How deep it is nested.
    pub depth: usize,
    pub text: String,
    /// The instruction that it was made from.
    pub address: Option<u32>,
}

/// A function as Rust.
#[derive(Default)]
pub struct Rust {
    pub lines: Vec<RustLine>,
    pub variables: Vec<RustVariable>,
    pub marks: Vec<RustMark>,
}

/// A structure or a field in the lines. The same word can mean several of them, so each place
/// where one stands has its own mark.
#[derive(Debug, PartialEq)]
pub struct RustMark {
    pub line: usize,
    /// How many UTF-16 units of the line are before the word.
    pub at: usize,
    pub word: String,
    /// Names are given to this, with `Known::rename`.
    pub id: String,
    /// The user named the structure or one of its fields, here or in another function.
    pub is_known: bool,
}

/// A word in the lines that stands for a variable.
#[derive(Debug, PartialEq)]
pub struct RustVariable {
    pub word: String,
    /// Stays the same when the file is opened again. Names are given to this.
    pub id: String,
}

/// Writes a function as Rust.
pub fn write_rust(program: &Program, function: Function) -> Vec<RustLine> {
    write_named_rust(program, function, &HashMap::new(), &Known::default()).lines
}

/// Writes a function as Rust, with names that the user gave to variables, by their `id`, and to
/// structures.
pub fn write_named_rust(
    program: &Program,
    function: Function,
    names: &HashMap<String, String>,
    known: &Known,
) -> Rust {
    write_shown(program, function, names, known).rust
}

/// A function in the form that is shown.
#[derive(Default)]
struct Shown {
    rust: Rust,
    seen: Vec<Seen>,
    /// The short ends that have a label.
    ends: HashSet<usize>,
}

fn write_shown(
    program: &Program,
    function: Function,
    names: &HashMap<String, String>,
    known: &Known,
) -> Shown {
    // Where a label was necessary is only known at the end. Then it starts again without them.
    let mut labels = HashSet::new();
    for _ in 0..MOST_ROUNDS {
        let Some(shown) = write_tree(program, function, names, known, Some(&labels)) else {
            break;
        };
        let count = labels.len();
        labels.extend(&shown.ends);
        if labels.len() == count {
            return shown;
        }
    }
    let splits = (!labels.is_empty()).then_some(&labels);
    splits
        .and_then(|labels| write_tree(program, function, names, known, Some(labels)))
        // The few functions that have no tree are written with a number for each block. Ends that
        // are there twice would have the same number.
        .or_else(|| write_tree(program, function, names, known, None))
        .unwrap_or_default()
}

/// The instructions of a function as calculations, and the ways through them.
struct Draft {
    listing: Listing,
    blocks: Vec<lift::Block>,
    ways: Vec<Ways>,
    is_protected: bool,
}

fn draft(program: &Program, function: Function) -> Draft {
    let listing = list_function(program, function);
    let counts = RefCell::new(HashMap::new());
    let mut blocks = lift(program, &listing, &|address| {
        let mut counts = counts.borrow_mut();
        let count = counts.entry(address);
        *count.or_insert_with(|| count_stack_arguments(program, address))
    });
    let mut ways = ways_of(program, &listing, &blocks);
    let is_protected = remove_checks(program, &mut blocks, &mut ways);
    Draft {
        listing,
        blocks,
        ways,
        is_protected,
    }
}

/// Puts the calculations together. Also says whether it is open what the function gives back.
fn flow_of<'a>(
    program: &Program,
    function: Function,
    (blocks, is_protected): (Vec<lift::Block>, bool),
    ways: &'a [Ways],
    order: &'a [usize],
) -> (Flow<'a>, bool) {
    let mut flow = Flow {
        blocks,
        ways,
        order,
        is_64_bit: has_register_arguments(program),
        is_arm: program.has_arm_code(),
        rules: rules_for(program),
        shown: Default::default(),
        gives_decimal: false,
        unsure: 0,
    };
    flow.find_decimal_result();
    if !function.is_part {
        flow.forget_result();
    }
    let has_open_result = !flow.gives_decimal && flow.may_give_decimal();
    flow.simplify();
    if is_protected {
        flow.remove_secret(program);
    }
    (flow, has_open_result)
}

fn types_of(
    program: &Program,
    function: Function,
    flow: &Flow,
    variables: &Variables,
    known: &Known,
) -> Types {
    let origin = Origin {
        known,
        function: function.start,
        is_part: function.is_part,
        base: program.header.image_base,
    };
    let word = program.header.kind.address_size() as u8;
    Types::find(flow, variables, word, &origin)
}

/// The addresses that a function uses, and what it does with them. Nothing is written.
fn look_at(program: &Program, function: Function) -> Vec<Seen> {
    let draft = draft(program, function);
    let order = reached(&draft.ways);
    let blocks = (draft.blocks, draft.is_protected);
    let (flow, _) = flow_of(program, function, blocks, &draft.ways, &order);
    let variables = Variables::find(&flow);
    let types = types_of(program, function, &flow, &variables, &Known::default());
    let rules = rules_for(program);
    types.seen(&flow, &variables, (rules.arguments, rules.first_on_stack))
}

/// `labels`: short ends are written again where they are decided, and the ends with these labels
/// for all that lead there. Nothing if that is not possible.
fn write_tree(
    program: &Program,
    function: Function,
    names: &HashMap<String, String>,
    known: &Known,
    labels: Option<&HashSet<usize>>,
) -> Option<Shown> {
    let Draft {
        listing,
        mut blocks,
        mut ways,
        is_protected,
    } = draft(program, function);
    let mut copies = Vec::new();
    if let Some(labels) = labels {
        copies = split_ends(&mut blocks, &mut ways, labels);
        for copy in split_entries(&mut blocks, &mut ways) {
            let first = copy.checked_sub(listing.blocks.len());
            copies.push(first.map_or(copy, |place| copies[place]));
        }
    }
    // For each block the one of the listing that it stands for.
    let listed = (0..listing.blocks.len()).chain(copies.iter().copied());
    let listed: Vec<&Block> = listed.map(|block| &listing.blocks[block]).collect();
    let order = reached(&ways);
    let blocks = (blocks, is_protected);
    let (flow, has_open_result) = flow_of(program, function, blocks, &ways, &order);

    let place = |address: u32| program.header.image_base.wrapping_add(address.into());
    let starts = listed.iter();
    let starts: Vec<u64> = starts
        .map(|block| place(listing.lines[block.first].address))
        .collect();
    let switches = listed.iter().map(|block| {
        let switch = program.code.switch_at(listing.lines[block.end - 1].address);
        switch.map_or(&[][..], |switch| &switch.cases)
    });
    let mut variables = Variables::find(&flow);
    let called = |target: &lift::Target| match target {
        lift::Target::Place(address) => program.name_of(*address),
        lift::Target::Value(Value::Read { place, .. }) => match **place {
            Value::Number(place) => {
                let address = place.checked_sub(program.header.image_base)?;
                program.name_of(address.try_into().ok()?)
            }
            _ => None,
        },
        _ => None,
    };
    let slot_names = variables.give_names(
        &flow,
        names,
        |target| names_of(program.header.format, &called(target)?),
        |slot| slot_id(slot, function.is_part),
    );
    let types = types_of(program, function, &flow, &variables, known);
    let mut writer = Writer::new(
        program,
        &flow,
        starts.clone(),
        switches.collect(),
        &variables,
        &types,
        slot_names,
    );
    writer.is_part = function.is_part;
    writer.has_open_result = has_open_result;
    writer.write_structures();
    let name = as_name(&program.name_of(function.start).unwrap_or_default());
    writer.write_head(&name, flow.used_at_start(), &order);
    writer.depth = 1;
    if let Some(note) = unsure_note(&flow) {
        writer.add(note);
    }
    let is_empty: Vec<bool> = (0..ways.len()).map(|b| writer.is_empty(b)).collect();
    let short = skip_empty(&ways, &is_empty);
    let same: Vec<usize> = (0..ways.len())
        .map(|block| match block.checked_sub(listing.blocks.len()) {
            Some(copy) if is_same(&flow, &variables, block, copies[copy]) => copies[copy],
            _ => block,
        })
        .collect();
    let tree =
        (order.len() <= MOST_BLOCKS).then(|| build(&short, &reached(&short), &is_empty, &same));
    let mut ends = HashSet::new();
    match tree.flatten() {
        Some(nodes) => {
            labels_in(&nodes, &mut ends);
            writer.write_nodes(&nodes);
        }
        None if !copies.is_empty() => return None,
        None => writer.write_match(&order),
    }

    // Better to say that something is missing than to leave it out.
    let mut is_reached = vec![false; ways.len()];
    order.iter().for_each(|&block| is_reached[block] = true);
    let missing: Vec<String> = (0..ways.len())
        .filter(|&block| !is_reached[block] && !is_filling(&flow.blocks[block]))
        .map(|block| format!("{:#x}", starts[block]))
        .collect();
    // The rest of a function that only jumps to another file is for the loader.
    let is_stub =
        program.header.format == Format::Linux && program.is_library_function(function.start);
    if !missing.is_empty() && !is_stub {
        let names = missing[..missing.len().min(MOST_NAMED_BLOCKS)].join(", ");
        writer.add(format!(
            "// {} more blocks are not shown, because it is not known how they are reached: {names}",
            missing.len()
        ));
    }
    if listing.is_cut {
        writer.add("// The function is longer. The rest is not shown.");
    }
    writer.depth = 0;
    writer.add("}");
    let rules = rules_for(program);
    let seen = types.seen(&flow, &variables, (rules.arguments, rules.first_on_stack));
    let words = writer.words.into_inner().into_iter();
    let mut variables: Vec<RustVariable> =
        words.map(|(word, id)| RustVariable { word, id }).collect();
    variables.sort_by(|a, b| a.word.cmp(&b.word));
    let rust = Rust {
        lines: writer.lines,
        variables,
        marks: writer.marks,
    };
    ends.retain(|&end| ways[end].is_empty() && is_short_end(&flow.blocks[end]));
    Some(Shown { rust, seen, ends })
}

/// Whether two blocks do the same with the same variables.
fn is_same(flow: &Flow, variables: &Variables, a: usize, b: usize) -> bool {
    let (a_steps, b_steps) = (&flow.blocks[a].steps, &flow.blocks[b].steps);
    let reads = |block: usize, place: usize, register: u8| variables.read((block, place), register);
    a_steps == b_steps
        && (0..a_steps.len())
            .all(|place| (0..PLACES).all(|r| reads(a, place, r) == reads(b, place, r)))
}

fn ways_of(program: &Program, listing: &Listing, blocks: &[lift::Block]) -> Vec<Ways> {
    let mut ways: Vec<Ways> = listing
        .blocks
        .iter()
        .map(|block| block.ways.iter().map(|way| way.to).collect())
        .collect();
    add_cases(blocks, &mut ways);
    for (block, ways) in listing.blocks.iter().zip(&mut ways) {
        let jump = listing.lines[block.end - 1].address;
        // Two ways would mean yes and no. The same way twice does no harm.
        if ways.len() == 2 && program.code.switch_at(jump).is_some() {
            ways.push(ways[1]);
        }
    }
    ways
}

/// Says which saved registers are left out although the function could still read them.
fn unsure_note(flow: &Flow) -> Option<String> {
    let size = if flow.is_64_bit { 8 } else { 4 };
    let names = (0..PLACES).filter(|place| flow.unsure >> place & 1 == 1);
    let names: Vec<String> = names
        .map(|place| register_name(flow.is_arm, place, size))
        .collect();
    (!names.is_empty()).then(|| {
        let names = names.join(", ");
        format!(
            "// Not shown: the saved {names}. An address on the stack is calculated and could lead there."
        )
    })
}

/// How many arguments on the stack a function of a 32-bit program looks at.
fn count_stack_arguments(program: &Program, address: u32) -> Option<u8> {
    let function = program.code.function_at(address)?;
    if function.start != address || function.end - function.start > LONGEST_COUNTED {
        return None;
    }
    let listing = list_function(program, function);
    // Here it is not asked again how many arguments other functions look at, so this ends.
    let blocks = lift(program, &listing, &|_| None);
    let ways = ways_of(program, &listing, &blocks);
    let order = reached(&ways);
    let flow = Flow {
        blocks,
        ways: &ways,
        order: &order,
        is_64_bit: false,
        is_arm: false,
        rules: rules_for(program),
        shown: Default::default(),
        gives_decimal: false,
        unsure: 0,
    };
    flow.count_stack_arguments()
}

/// If there is one jump through a table, the blocks that nothing else leads to are its cases.
fn add_cases(blocks: &[lift::Block], ways: &mut [Ways]) {
    let is_jump = |block: &lift::Block| {
        let last = block.steps.last();
        matches!(last, Some(step) if matches!(step.action, Action::Jump(_)))
    };
    let jumps: Vec<usize> = (0..blocks.len())
        .filter(|&b| is_jump(&blocks[b]) && ways[b].is_empty())
        .collect();
    let [jump] = jumps[..] else { return };
    let mut is_target = vec![false; blocks.len()];
    ways.iter().flatten().for_each(|&to| is_target[to] = true);
    let cases: Ways = (1..blocks.len())
        .filter(|&block| !is_target[block] && !is_filling(&blocks[block]))
        .collect();
    // With fewer it would look like an `if`.
    if cases.len() > 2 {
        ways[jump] = cases;
    }
}

/// Between functions and behind calls that never come back, compilers put `int3`.
fn is_filling(block: &lift::Block) -> bool {
    let mut steps = block.steps.iter();
    steps.all(|step| matches!(&step.action, Action::Raw { text, .. } if text == "int3"))
}

/// A name that Rust allows. Names from C++ have many other signs.
fn as_name(name: &str) -> String {
    let mut name: String = name
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '_'
            }
        })
        .collect();
    if name.starts_with(|letter: char| letter.is_ascii_digit()) {
        name.insert(0, '_');
    }
    name
}

#[cfg(test)]
mod tests;
