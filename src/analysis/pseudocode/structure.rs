//! Turns the jumps between blocks into `if`, `loop` and labelled blocks.
//!
//! The method is the one of Norman Ramsey, "Beyond Relooper" (2022). A block "rules" another one if
//! every way to it goes through the first. Blocks are nested in the blocks that rule them. A block
//! that is reached in several ways stands after a labelled block, and `break` leads there.
//!
//! This works if each loop is entered only at its top. Compilers almost always do that. For the
//! rest there is no tree, and the caller writes a `loop` with a `match` instead.

/// A piece of the result. Numbers are the places of blocks.
#[derive(Debug, PartialEq)]
pub enum Node {
    Block(usize),
    /// The condition at the end of `block`, or its opposite.
    If {
        block: usize,
        opposite: bool,
        then: Vec<Node>,
        other: Vec<Node>,
    },
    /// Starts again when its end is reached.
    Loop {
        label: usize,
        body: Vec<Node>,
    },
    /// `break` leads to its end.
    Labelled {
        label: usize,
        body: Vec<Node>,
    },
    /// Several ways that are chosen by a value.
    Match {
        block: usize,
        cases: Vec<(usize, Vec<Node>)>,
    },
    Break(usize),
    Continue(usize),
    /// Ends the loop with this label.
    Leave(usize),
}

/// The next blocks. With two of them, the first one is for a condition that is true. More of them
/// are the cases of a `match`.
pub type Ways = Vec<usize>;

/// The blocks that can be reached from the first one, each before the blocks that follow it.
pub fn reached(ways: &[Ways]) -> Vec<usize> {
    let mut order = Vec::new();
    let mut seen = vec![false; ways.len()];
    let mut open = Vec::new();
    if !ways.is_empty() {
        seen[0] = true;
        open.push((0, 0));
    }
    while let Some((block, way)) = open.last_mut() {
        match ways[*block].get(*way) {
            Some(&next) => {
                *way += 1;
                if !seen[next] {
                    seen[next] = true;
                    open.push((next, 0));
                }
            }
            None => {
                order.push(*block);
                open.pop();
            }
        }
    }
    order.reverse();
    order
}

/// Builds the tree, or nothing if a loop is entered in the middle.
pub fn build(ways: &[Ways], order: &[usize]) -> Option<Vec<Node>> {
    let mut builder = Builder::new(ways, order)?;
    Some(builder.tree(*order.first()?, None))
}

struct Builder<'a> {
    ways: &'a [Ways],
    /// The place of each block in the order.
    number: Vec<usize>,
    /// Blocks that are reached in several ways, listed at the block that rules them.
    merges: Vec<Vec<usize>>,
    is_merge: Vec<bool>,
    is_loop: Vec<bool>,
    /// How many `break` lead to each block.
    breaks: Vec<usize>,
}

impl<'a> Builder<'a> {
    fn new(ways: &'a [Ways], order: &[usize]) -> Option<Self> {
        let count = ways.len();
        let mut number = vec![usize::MAX; count];
        for (place, &block) in order.iter().enumerate() {
            number[block] = place;
        }

        let mut before = vec![Vec::new(); count];
        let mut is_loop = vec![false; count];
        for &block in order {
            let mut nexts = ways[block].clone();
            nexts.sort_unstable();
            nexts.dedup();
            for next in nexts {
                if number[next] <= number[block] {
                    is_loop[next] = true;
                }
                before[next].push(block);
            }
        }

        let ruler = find_rulers(order, &number, &before);
        let mut merges = vec![Vec::new(); count];
        let mut is_merge = vec![false; count];
        // The last ones first: they are the outermost labelled blocks.
        for &block in order.iter().rev() {
            let (back, forward): (Vec<usize>, Vec<usize>) = before[block]
                .iter()
                .partition(|&&from| number[block] <= number[from]);
            if back
                .iter()
                .any(|&from| !rules(&ruler, &number, block, from))
            {
                return None;
            }
            if forward.len() > 1 {
                is_merge[block] = true;
                merges[ruler[block]].push(block);
            }
        }
        Some(Builder {
            ways,
            number,
            merges,
            is_merge,
            is_loop,
            breaks: vec![0; count],
        })
    }

    /// A block and everything that it rules. `after` is where the end of this part leads anyway.
    fn tree(&mut self, block: usize, after: Option<usize>) -> Vec<Node> {
        let merges = std::mem::take(&mut self.merges[block]);
        if self.is_loop[block] {
            let body = self.within(block, &merges, Some(block));
            self.new_loop(block, body)
        } else {
            self.within(block, &merges, after)
        }
    }

    /// A loop. A part that is only run after it is moved behind it.
    fn new_loop(&self, label: usize, mut body: Vec<Node>) -> Vec<Node> {
        // `if a { continue } break x` is `if !a { break x }`.
        if let [
            ..,
            Node::If {
                opposite,
                then,
                other,
                ..
            },
            jump @ (Node::Break(_) | Node::Continue(_)),
        ] = &mut body[..]
            && other.is_empty()
            && then[..] == [Node::Continue(label)]
        {
            *opposite = !*opposite;
            std::mem::swap(&mut then[0], jump);
            body.pop();
        }
        for place in 0..body.len() {
            let is_last = place + 1 == body.len();
            let leaves = |nodes: &[Node]| self.ends(nodes) && !has(nodes, &Node::Continue(label));
            let rest_leaves = !is_last && leaves(&body[place + 1..]);
            let Node::If {
                opposite,
                then,
                other,
                ..
            } = &mut body[place]
            else {
                continue;
            };
            if !other.is_empty() {
                continue;
            }
            if leaves(then) {
                let mut after = std::mem::replace(then, vec![Node::Leave(label)]);
                let mut nodes = vec![Node::Loop { label, body }];
                nodes.append(&mut after);
                return nodes;
            }
            if rest_leaves && then.last() == Some(&Node::Continue(label)) {
                *opposite = !*opposite;
                let mut again = std::mem::replace(then, vec![Node::Leave(label)]);
                again.pop();
                let mut after = body.split_off(place + 1);
                body.append(&mut again);
                let mut nodes = vec![Node::Loop { label, body }];
                nodes.append(&mut after);
                return nodes;
            }
        }
        vec![Node::Loop { label, body }]
    }

    /// Whether nothing runs after these nodes.
    fn ends(&self, nodes: &[Node]) -> bool {
        match nodes.last() {
            Some(Node::Block(block)) => self.ways[*block].is_empty(),
            Some(Node::If { then, other, .. }) => self.ends(then) && self.ends(other),
            Some(Node::Match { cases, .. }) => cases.iter().all(|(_, nodes)| self.ends(nodes)),
            Some(Node::Loop { label, body }) => !has(body, &Node::Leave(*label)),
            Some(Node::Break(_) | Node::Continue(_) | Node::Leave(_)) => true,
            Some(Node::Labelled { .. }) | None => false,
        }
    }

    fn within(&mut self, block: usize, merges: &[usize], after: Option<usize>) -> Vec<Node> {
        if let Some((&merge, inner)) = merges.split_first() {
            let body = self.within(block, inner, Some(merge));
            let mut nodes = self.labelled(merge, body);
            nodes.extend(self.tree(merge, after));
            return nodes;
        }

        let mut nodes = vec![Node::Block(block)];
        match self.ways[block][..] {
            [] => {}
            [next] => nodes.extend(self.way(block, next, after)),
            [yes, no] if yes == no => nodes.extend(self.way(block, yes, after)),
            [_, _, _, ..] => {
                let mut targets = self.ways[block].clone();
                targets.sort_unstable();
                targets.dedup();
                let cases = targets.iter().map(|&to| (to, self.way(block, to, after)));
                let cases = cases.collect();
                nodes.push(Node::Match { block, cases });
            }
            [yes, no] => {
                // The shorter part goes into the `if`: it always ends with a jump.
                let opposite = self.is_jump(block, no) && !self.is_jump(block, yes);
                let (first, second) = if opposite { (no, yes) } else { (yes, no) };
                let then = self.way(block, first, None);
                nodes.push(Node::If {
                    block,
                    opposite,
                    then,
                    other: Vec::new(),
                });
                nodes.extend(self.way(block, second, after));
            }
        }
        nodes
    }

    fn is_jump(&self, from: usize, to: usize) -> bool {
        self.number[to] <= self.number[from] || self.is_merge[to]
    }

    fn way(&mut self, from: usize, to: usize, after: Option<usize>) -> Vec<Node> {
        if after == Some(to) {
            Vec::new()
        } else if self.number[to] <= self.number[from] {
            vec![Node::Continue(to)]
        } else if self.is_merge[to] {
            self.breaks[to] += 1;
            vec![Node::Break(to)]
        } else {
            self.tree(to, after)
        }
    }

    /// A labelled block, or something simpler that does the same.
    fn labelled(&mut self, label: usize, mut body: Vec<Node>) -> Vec<Node> {
        // The end of the block comes next anyway.
        if body.last() == Some(&Node::Break(label)) {
            body.pop();
            self.breaks[label] -= 1;
        }
        if self.breaks[label] == 0 {
            return body;
        }
        // `if a { b; break } c` is `if a { b } else { c }`, if nothing else breaks out.
        let place = body.iter().position(
            |node| matches!(node, Node::If { then, .. } if then.last() == Some(&Node::Break(label))),
        );
        if let (1, Some(place)) = (self.breaks[label], place) {
            let rest = body.split_off(place + 1);
            if let Some(Node::If {
                opposite,
                then,
                other,
                ..
            }) = body.last_mut()
            {
                then.pop();
                *other = rest;
                if then.is_empty() {
                    *opposite = !*opposite;
                    std::mem::swap(then, other);
                }
            }
            return body;
        }
        vec![Node::Labelled { label, body }]
    }
}

/// Whether a node is among these nodes or inside of them.
pub fn has(nodes: &[Node], wanted: &Node) -> bool {
    nodes.iter().any(|node| {
        node == wanted
            || match node {
                Node::If { then, other, .. } => has(then, wanted) || has(other, wanted),
                Node::Loop { body, .. } | Node::Labelled { body, .. } => has(body, wanted),
                Node::Match { cases, .. } => cases.iter().any(|(_, nodes)| has(nodes, wanted)),
                _ => false,
            }
    })
}

/// The nearest block that rules each block (Cooper, Harvey and Kennedy: "A Simple, Fast Dominance
/// Algorithm"). The first block rules itself.
fn find_rulers(order: &[usize], number: &[usize], before: &[Vec<usize>]) -> Vec<usize> {
    let mut ruler = vec![usize::MAX; before.len()];
    let Some((&first, rest)) = order.split_first() else {
        return ruler;
    };
    ruler[first] = first;
    let mut has_changed = true;
    while has_changed {
        has_changed = false;
        for &block in rest {
            let known = before[block].iter().filter(|&&b| ruler[b] != usize::MAX);
            let nearest = known.copied().reduce(|mut a, mut b| {
                while a != b {
                    while number[a] > number[b] {
                        a = ruler[a];
                    }
                    while number[b] > number[a] {
                        b = ruler[b];
                    }
                }
                a
            });
            if let Some(nearest) = nearest
                && ruler[block] != nearest
            {
                ruler[block] = nearest;
                has_changed = true;
            }
        }
    }
    ruler
}

fn rules(ruler: &[usize], number: &[usize], upper: usize, mut lower: usize) -> bool {
    while number[lower] > number[upper] {
        lower = ruler[lower];
    }
    lower == upper
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(ways: &[Ways]) -> Option<Vec<Node>> {
        build(ways, &reached(ways))
    }

    #[test]
    fn a_branch_becomes_if_and_else() {
        let nodes = tree(&[vec![1, 2], vec![3], vec![3], vec![]]).unwrap();
        assert_eq!(nodes.len(), 3);
        assert!(matches!(&nodes[1], Node::If { then, other, .. }
            if then.len() == 1 && other.len() == 1));
        assert_eq!(nodes[2], Node::Block(3));
    }

    #[test]
    fn a_way_back_becomes_a_loop() {
        let nodes = tree(&[vec![1], vec![1, 2], vec![]]).unwrap();
        assert!(matches!(&nodes[1], Node::Loop { label: 1, .. }));
        // What comes after the loop stands behind it.
        assert_eq!(nodes[2], Node::Block(2));
    }

    #[test]
    fn a_loop_with_two_entries_has_no_tree() {
        assert_eq!(tree(&[vec![1, 2], vec![2], vec![1]]), None);
    }

    /// How a part ended.
    enum End {
        Through,
        Break(usize),
        Continue(usize),
        Leave(usize),
        Stop,
    }

    /// Runs the tree and writes down the blocks that it comes to.
    fn run(
        nodes: &[Node],
        ways: &[Ways],
        coin: &mut dyn FnMut() -> usize,
        path: &mut Vec<usize>,
    ) -> End {
        let mut chosen = 0;
        for node in nodes {
            let end = match node {
                Node::Block(block) => {
                    path.push(*block);
                    if path.len() > 60 || ways[*block].is_empty() {
                        return End::Stop;
                    }
                    if ways[*block].len() > 1 {
                        chosen = ways[*block][coin() % ways[*block].len()];
                    }
                    End::Through
                }
                Node::If {
                    block,
                    opposite,
                    then,
                    other,
                } => {
                    let part = if (chosen == ways[*block][0]) != *opposite {
                        then
                    } else {
                        other
                    };
                    run(part, ways, coin, path)
                }
                Node::Loop { label, body } => loop {
                    match run(body, ways, coin, path) {
                        End::Through => {}
                        End::Continue(to) if to == *label => {}
                        End::Leave(to) if to == *label => break End::Through,
                        end => break end,
                    }
                },
                Node::Labelled { label, body } => match run(body, ways, coin, path) {
                    End::Break(to) if to == *label => End::Through,
                    end => end,
                },
                Node::Break(to) => End::Break(*to),
                Node::Continue(to) => End::Continue(*to),
                Node::Leave(to) => End::Leave(*to),
                Node::Match { cases, .. } => {
                    let case = cases.iter().find(|(to, _)| *to == chosen).unwrap();
                    run(&case.1, ways, coin, path)
                }
            };
            if !matches!(end, End::Through) {
                return end;
            }
        }
        End::Through
    }

    /// The tree must go the same way as the jumps, whatever the conditions say.
    #[test]
    fn the_tree_does_the_same_as_the_jumps() {
        let mut seed = 7_u64;
        let mut random = move |below: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        let mut trees = 0;
        for _ in 0..20_000 {
            let count = 2 + random(9);
            let ways: Vec<Ways> = (0..count)
                .map(|_| {
                    (0..[0, 1, 1, 2, 2, 2, 3][random(7) as usize])
                        .map(|_| random(count) as usize)
                        .collect()
                })
                .collect();
            let Some(nodes) = tree(&ways) else { continue };
            trees += 1;
            for _ in 0..4 {
                let coins: Vec<usize> = (0..70).map(|_| random(6) as usize).collect();

                let mut expected = vec![0];
                let mut coin = coins.iter();
                while expected.len() <= 60 {
                    let next = match ways[*expected.last().unwrap()][..] {
                        [] => break,
                        [next] => next,
                        ref several => several[coin.next().unwrap() % several.len()],
                    };
                    expected.push(next);
                }

                let mut coin = coins.iter();
                let mut path = Vec::new();
                let end = run(&nodes, &ways, &mut || *coin.next().unwrap(), &mut path);
                assert!(matches!(end, End::Stop), "{ways:?}\n{nodes:?}");
                assert_eq!(path, expected, "{ways:?}\n{nodes:?}");
            }
        }
        assert!(trees > 10_000);
    }
}
