//! Compilers let all ways out of a function share one end. For the reader `return 0;` is easier,
//! there where it is decided. So a short end is written again for each way that leads to it.

use std::collections::HashSet;

use crate::analysis::pseudocode::lift::{Action, Block};
use crate::analysis::pseudocode::structure::Ways;
use crate::analysis::pseudocode::value::*;

/// So many ends are written again at most.
const MOST_COPIES: usize = 100;

/// Gives blocks that decide the result an end of their own, and all that lead to an end that had a
/// label without this. `labels`: the blocks with one. Returns for each new block which one
/// it is a copy of.
pub fn split_ends(
    blocks: &mut Vec<Block>,
    ways: &mut Vec<Ways>,
    labels: &HashSet<usize>,
) -> Vec<usize> {
    let count = blocks.len();
    let is_repeated = repeated(ways);
    let mut copies = Vec::new();
    // An end that gets a copy can make the block before it an end too.
    let mut has_changed = true;
    while has_changed {
        has_changed = false;
        for end in 0..count {
            if !ways[end].is_empty() || !is_short_end(&blocks[end]) {
                continue;
            }
            let leads_here = |block: &usize| ways[*block].contains(&end);
            let before: Vec<usize> = (0..blocks.len()).filter(leads_here).collect();
            let decides = blocks[end]
                .steps
                .iter()
                .any(|step| sets_result(&step.action));
            let is_labelled = labels.contains(&end);
            // `if x { .. } return 0;` is as easy as it gets.
            let is_simple = !before
                .iter()
                .any(|&block| block >= count || is_repeated[block]);
            if before.len() == 2 && is_simple && decides && !is_labelled {
                continue;
            }
            // The last one keeps the old end.
            let mut others = before.len();
            for from in before {
                let is_choice = ways[from].len() > 2;
                if others < 2 || copies.len() == MOST_COPIES {
                    break;
                }
                if is_choice || !(is_labelled || decides || leaves_result(&blocks[from])) {
                    continue;
                }
                others -= 1;
                let new = blocks.len();
                blocks.push(blocks[end].clone());
                ways.push(Vec::new());
                copies.push(end);
                let old = ways[from].iter_mut().filter(|way| **way == end);
                old.for_each(|way| *way = new);
                has_changed = true;
            }
        }
        // A block with one way to an end, and nothing else, becomes an end itself.
        for block in 0..count {
            let [next] = ways[block][..] else { continue };
            let is_own = ways[next].is_empty() && is_short_end(&blocks[next]);
            let only = ways.iter().filter(|ways| ways.contains(&next)).count() == 1;
            let is_short = blocks[block]
                .steps
                .iter()
                .all(|step| is_plain(&step.action));
            if is_own && only && is_short && blocks[block].question.is_none() {
                let steps = std::mem::take(&mut blocks[next].steps);
                blocks[block].steps.extend(steps);
                ways[block].clear();
                has_changed = true;
            }
        }
    }
    copies
}

/// Which blocks are probably in a loop: those between a jump back and where it leads, in the order
/// of the file. It only decides what is easier to read.
fn repeated(ways: &[Ways]) -> Vec<bool> {
    let mut changes = vec![0_i32; ways.len() + 1];
    for (block, ways) in ways.iter().enumerate() {
        for &way in ways.iter().filter(|&&way| way <= block) {
            changes[way] += 1;
            changes[block + 1] -= 1;
        }
    }
    let mut depth = 0;
    let depths = changes.iter().map(|change| {
        depth += change;
        depth > 0
    });
    depths.take(ways.len()).collect()
}

/// Gives registers back, and maybe says the result.
pub fn is_short_end(block: &Block) -> bool {
    let Some((last, steps)) = block.steps.split_last() else {
        return false;
    };
    let results = steps
        .iter()
        .filter(|step| sets_result(&step.action))
        .count();
    matches!(last.action, Action::Return(_))
        && results <= 1
        && steps.iter().all(|step| is_plain(&step.action))
}

/// The step only moves the stack, fetches a saved register or says the result.
fn is_plain(action: &Action) -> bool {
    let of_stack = |place: &Value| {
        let mut is_stack = true;
        place.each(&mut |part| {
            if let Value::Variable(variable) = part {
                is_stack &= [RSP, RBP].map(Variable::Register).contains(variable);
            }
        });
        is_stack && !matches!(place, Value::Number(_))
    };
    match action {
        Action::Pop(_) => true,
        Action::Set(Variable::Register(RSP), value) => of_stack(value),
        Action::Set(Variable::Register(place), Value::Read { place: from, .. }) => {
            *place != RAX && of_stack(from)
        }
        action => sets_result(action),
    }
}

fn sets_result(action: &Action) -> bool {
    let Action::Set(Variable::Register(RAX), value) = action else {
        return false;
    };
    match value {
        Value::Number(_) | Value::Variable(_) => true,
        Value::Cut { value, .. } => matches!(**value, Value::Variable(_)),
        _ => false,
    }
}

/// What is in `rax` at the end of the block was put there as a result.
fn leaves_result(block: &Block) -> bool {
    let mut steps = block.steps.iter().rev();
    let last = steps.find(|step| {
        let action = &step.action;
        matches!(action, Action::Call { .. }) || super::written_by(action) >> RAX & 1 == 1
    });
    last.is_some_and(|step| sets_result(&step.action))
}
