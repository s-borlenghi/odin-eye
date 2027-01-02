//! Some loops are entered at two places, because a compiler jumps over a part of the first round.
//! Rust has no such loop. If the block at one of the places is written twice, once before the loop
//! and once inside, only one entry is left.

use crate::analysis::pseudocode::lift::Block;
use crate::analysis::pseudocode::structure::{Ways, find_entry};

/// So many blocks are written twice at most.
const MOST_COPIES: usize = 30;
/// Longer ones are not.
const MOST_STEPS: usize = 12;

/// Returns for each new block which one it is a copy of.
pub fn split_entries(blocks: &mut Vec<Block>, ways: &mut Vec<Ways>) -> Vec<usize> {
    let mut copies = Vec::new();
    while copies.len() < MOST_COPIES {
        let length = |block: usize| blocks[block].steps.len();
        let entry = find_entry(ways, |block| {
            (length(block) <= MOST_STEPS && ways[block].len() <= 2).then(|| length(block))
        });
        let Some((entry, outside)) = entry else {
            break;
        };
        let new = blocks.len();
        blocks.push(blocks[entry].clone());
        ways.push(ways[entry].clone());
        copies.push(entry);
        for from in outside {
            let old = ways[from].iter_mut().filter(|way| **way == entry);
            old.for_each(|way| *way = new);
        }
    }
    copies
}
