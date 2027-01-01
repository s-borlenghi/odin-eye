//! Turns the jumps between blocks into `if`, `loop` and labelled blocks.
//!
//! The method is the one of Norman Ramsey, "Beyond Relooper" (2022). A block "rules" another one if
//! every way to it goes through the first. Blocks are nested in the blocks that rule them. A block
//! that is reached in several ways stands after a labelled block, and `break` leads there.
//!
//! This works if each loop is entered only at its top. Compilers almost always do that. For the
//! rest there is no tree, and the caller writes a `loop` with a `match` instead.

/// The same label around at most this many ways out is replaced by nested `if`. With more of them, as
/// for a common end after errors, the label is easier to read.
const MOST_MOVED_BREAKS: usize = 3;

/// What an `if` asks.
#[derive(Debug, PartialEq, Clone)]
pub enum Test {
    /// The condition at the end of a block, or its opposite.
    Is { block: usize, opposite: bool },
    /// Both must be true. The second one is only asked if the first one is.
    And(Box<Test>, Box<Test>),
    /// One must be true. The second one is only asked if the first one is not.
    Or(Box<Test>, Box<Test>),
}

impl Test {
    pub fn opposite(self) -> Test {
        match self {
            Test::Is { block, opposite } => Test::Is {
                block,
                opposite: !opposite,
            },
            Test::And(a, b) => Test::Or(Box::new(a.opposite()), Box::new(b.opposite())),
            Test::Or(a, b) => Test::And(Box::new(a.opposite()), Box::new(b.opposite())),
        }
    }

    /// The block whose end asks first.
    pub fn first(&self) -> usize {
        match self {
            Test::Is { block, .. } => *block,
            Test::And(a, _) | Test::Or(a, _) => a.first(),
        }
    }

    fn and(&mut self, second: Test) {
        let first = self.clone();
        *self = Test::And(Box::new(first), Box::new(second));
    }

    fn or(&mut self, second: Test) {
        let first = self.clone();
        *self = Test::Or(Box::new(first), Box::new(second));
    }

    fn turn(&mut self) {
        let empty = Test::Is {
            block: 0,
            opposite: false,
        };
        *self = std::mem::replace(self, empty).opposite();
    }
}

/// A piece of the result. Numbers are the places of blocks.
#[derive(Debug, PartialEq, Clone)]
pub enum Node {
    Block(usize),
    If {
        test: Test,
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
///
/// `is_empty` says which blocks do nothing but ask. Their question can be joined with another one.
pub fn build(ways: &[Ways], order: &[usize], is_empty: &[bool]) -> Option<Vec<Node>> {
    let mut builder = Builder::new(ways, order, is_empty)?;
    Some(builder.tree(*order.first()?, None))
}

struct Builder<'a> {
    ways: &'a [Ways],
    is_empty: &'a [bool],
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
    fn new(ways: &'a [Ways], order: &[usize], is_empty: &'a [bool]) -> Option<Self> {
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
            is_empty,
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
            Node::If { test, then, other },
            jump @ (Node::Break(_) | Node::Continue(_)),
        ] = &mut body[..]
            && other.is_empty()
            && then[..] == [Node::Continue(label)]
        {
            test.turn();
            std::mem::swap(&mut then[0], jump);
            body.pop();
        }
        for place in 0..body.len() {
            let is_last = place + 1 == body.len();
            let leaves = |nodes: &[Node]| self.ends(nodes) && !has(nodes, &Node::Continue(label));
            let rest_leaves = !is_last && leaves(&body[place + 1..]);
            let Node::If { test, then, other } = &mut body[place] else {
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
                test.turn();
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
                    test: Test::Is { block, opposite },
                    then,
                    other: Vec::new(),
                });
                nodes.extend(self.way(block, second, after));
                self.join(&mut nodes);
            }
        }
        nodes
    }

    /// Makes one `if` of two: of `if a { if b { x } }`, and of `if a { jump } if b { jump }`.
    fn join(&mut self, nodes: &mut Vec<Node>) {
        if let Some(Node::If { test, then, other }) = nodes.get_mut(1)
            && other.is_empty()
            && let [Node::Block(block), Node::If { other, .. }] = &then[..]
            && other.is_empty()
            && self.is_empty[*block]
            && let Some(Node::If {
                test: second,
                then: inner,
                ..
            }) = then.pop()
        {
            test.and(second);
            *then = inner;
        }
        let [
            _,
            Node::If { then, other, .. },
            Node::Block(block),
            rest @ ..,
        ] = &nodes[..]
        else {
            return;
        };
        let [jump @ (Node::Break(_) | Node::Continue(_))] = &then[..] else {
            return;
        };
        let (jump, block) = (jump.clone(), *block);
        if !other.is_empty() || !self.is_empty[block] {
            return;
        }
        let Some(Node::If { then, other, .. }) = rest.first() else {
            return;
        };
        let is_same = then[..] == [jump.clone()] && other.is_empty();
        // `if a { jump } if b { x } jump` is `if a || !b { jump } x`, if nothing runs after x.
        if !is_same {
            return;
        }
        if let Node::Break(label) = jump {
            self.breaks[label] -= 1;
        }
        nodes.remove(2);
        if let Node::If { test: second, .. } = nodes.remove(2)
            && let Some(Node::If { test, .. }) = nodes.get_mut(1)
        {
            test.or(second);
        }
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

    /// Removes each `break` to the end of these nodes, by moving what it jumps over into the other
    /// part of the `if`. `false` if that is not possible; then the nodes are not complete.
    fn move_breaks(&self, nodes: &mut Vec<Node>, label: usize) -> bool {
        let wanted = Node::Break(label);
        let Some(place) = nodes
            .iter()
            .position(|node| has(std::slice::from_ref(node), &wanted))
        else {
            return true;
        };
        let rest = nodes.split_off(place + 1);
        let is_last = rest.is_empty();
        match nodes.last_mut() {
            Some(Node::Break(_)) => {
                nodes.pop();
                is_last
            }
            Some(Node::If { test, then, other }) => {
                if !is_last {
                    if self.ends(then) {
                        other.extend(rest);
                    } else if !other.is_empty() && self.ends(other) {
                        then.extend(rest);
                    } else {
                        return false;
                    }
                }
                if !self.move_breaks(then, label) || !self.move_breaks(other, label) {
                    return false;
                }
                if then.is_empty() {
                    test.turn();
                    std::mem::swap(then, other);
                }
                true
            }
            Some(Node::Match { cases, .. }) if is_last => {
                let mut cases = cases.iter_mut();
                cases.all(|(_, nodes)| self.move_breaks(nodes, label))
            }
            _ => false,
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
        // `if a { b; break } c` is `if a { b } else { c }`.
        if self.breaks[label] <= MOST_MOVED_BREAKS {
            let mut simpler = body.clone();
            if self.move_breaks(&mut simpler, label) {
                return simpler;
            }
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
        build(ways, &reached(ways), &vec![false; ways.len()])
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

    /// Answers a question. Blocks that only ask have no node of their own after they were joined.
    fn ask(
        test: &Test,
        ways: &[Ways],
        coin: &mut dyn FnMut() -> usize,
        path: &mut Vec<usize>,
        chosen: Option<usize>,
    ) -> bool {
        match test {
            Test::Is { block, opposite } => {
                let chosen = chosen.unwrap_or_else(|| {
                    path.push(*block);
                    ways[*block][coin() % ways[*block].len()]
                });
                (chosen == ways[*block][0]) != *opposite
            }
            Test::And(a, b) => ask(a, ways, coin, path, chosen) && ask(b, ways, coin, path, None),
            Test::Or(a, b) => ask(a, ways, coin, path, chosen) || ask(b, ways, coin, path, None),
        }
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
                Node::If { test, then, other } => {
                    let part = match ask(test, ways, coin, path, Some(chosen)) {
                        true => then,
                        false => other,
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
            let is_empty: Vec<bool> = (0..count).map(|_| random(2) == 0).collect();
            let Some(nodes) = build(&ways, &reached(&ways), &is_empty) else {
                continue;
            };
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
                // Joined questions can add a few blocks after the limit.
                path.truncate(expected.len());
                assert_eq!(path, expected, "{ways:?}\n{nodes:?}");
            }
        }
        assert!(trees > 10_000);
    }
}
