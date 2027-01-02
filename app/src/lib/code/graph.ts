/**
 * Puts the blocks of a function into rows, from the first to the last, and draws the ways between
 * them (the method of Sugiyama).
 *
 * 1. Ways that lead back, as in loops, are found and turned around. O(V + E)
 * 2. Each block goes into the row after all blocks that lead to it. O(V + E)
 * 3. A way over several rows gets a small place in each of them, so it does not cross a block.
 * 4. The order in each row follows the middle of the neighbours. O(n log n) for each pass.
 */

export type WayKind = 'next' | 'yes' | 'no' | 'jump';
export type Box = { width: number; height: number; ways: readonly (readonly [number, WayKind])[] };
export type Point = { x: number; y: number };
export type Line = { kind: WayKind; isBack: boolean; points: Point[] };
/** `boxes` has the upper left corner of each block. */
export type Layout = { width: number; height: number; boxes: Point[]; lines: Line[] };

const GAP_X = 28;
const GAP_Y = 56;
const WAY_WIDTH = 10;
const PASSES = 6;
const EDGE = 40;

type Node = { width: number; height: number; row: number; x: number; up: number[]; down: number[] };
type Edge = { from: number; to: number; kind: WayKind; isBack: boolean };

export function layOut(boxes: readonly Box[]): Layout {
  if (boxes.length === 0) return { width: 0, height: 0, boxes: [], lines: [] };

  const edges = findEdges(boxes);
  const rowOf = findRows(boxes.length, edges);
  const nodes: Node[] = boxes.map((box, place) => (
    { width: box.width, height: box.height, row: rowOf[place]!, x: 0, up: [], down: [] }
  ));

  // The nodes that each way goes through, from the upper to the lower block.
  const chains = edges.map((edge) => {
    const upper = edge.isBack ? edge.to : edge.from;
    const lower = edge.isBack ? edge.from : edge.to;
    const chain = [upper];
    for (let row = rowOf[upper]! + 1; row < rowOf[lower]!; row++) {
      nodes.push({ width: WAY_WIDTH, height: 0, row, x: 0, up: [], down: [] });
      chain.push(nodes.length - 1);
    }
    // A block that leads to itself has no other row.
    if (upper !== lower) chain.push(lower);
    for (let place = 1; place < chain.length; place++) {
      nodes[chain[place - 1]!]!.down.push(chain[place]!);
      nodes[chain[place]!]!.up.push(chain[place - 1]!);
    }
    return chain;
  });

  const rows = sortRows(nodes);
  placeInRows(nodes, rows);

  const heights = rows.map((row) => Math.max(...row.map((node) => nodes[node]!.height)));
  const tops: number[] = [];
  let y = EDGE;
  for (const height of heights) {
    tops.push(y);
    y += height + GAP_Y;
  }

  // One by one: a big function has more nodes than a call can have arguments.
  let left = Infinity;
  for (const node of nodes) left = Math.min(left, node.x - node.width / 2);
  let right = 0;
  for (const node of nodes) {
    node.x -= left - EDGE;
    right = Math.max(right, node.x + node.width / 2 + EDGE);
  }

  const lines = edges.map((edge, place): Line => {
    const points = drawChain(chains[place]!, nodes, tops, heights);
    return { kind: edge.kind, isBack: edge.isBack, points: edge.isBack ? points.reverse() : points };
  });
  return {
    width: right,
    height: y - GAP_Y + EDGE,
    boxes: boxes.map((box, place) => (
      { x: nodes[place]!.x - box.width / 2, y: tops[rowOf[place]!]! }
    )),
    lines,
  };
}

/** Goes through all blocks, deep first. A way to a block that is still open leads back. */
function findEdges(boxes: readonly Box[]): Edge[] {
  const edges: Edge[] = [];
  const state = new Uint8Array(boxes.length); // 0 new, 1 open, 2 done
  for (let root = 0; root < boxes.length; root++) {
    if (state[root] !== 0) continue;
    state[root] = 1;
    // A list instead of calls: a long function would need too many of them.
    const open = [{ block: root, way: 0 }];
    while (open.length > 0) {
      const top = open.at(-1)!;
      const way = boxes[top.block]!.ways[top.way++];
      if (!way) {
        state[top.block] = 2;
        open.pop();
        continue;
      }
      const [to, kind] = way;
      edges.push({ from: top.block, to, kind, isBack: state[to] === 1 });
      if (state[to] === 0) {
        state[to] = 1;
        open.push({ block: to, way: 0 });
      }
    }
  }
  return edges;
}

/** The longest way from the start to each block. */
function findRows(count: number, edges: readonly Edge[]): number[] {
  const rows = new Array<number>(count).fill(0);
  const waiting = new Array<number>(count).fill(0);
  const next: number[][] = Array.from({ length: count }, () => []);
  for (const edge of edges) {
    if (edge.from === edge.to) continue;
    const [upper, lower] = edge.isBack ? [edge.to, edge.from] : [edge.from, edge.to];
    next[upper]!.push(lower);
    waiting[lower]!++;
  }
  const ready = [...rows.keys()].filter((block) => waiting[block] === 0);
  for (const block of ready) { // grows while it is read
    for (const lower of next[block]!) {
      rows[lower] = Math.max(rows[lower]!, rows[block]! + 1);
      if (--waiting[lower]! === 0) ready.push(lower);
    }
  }
  return rows;
}

/** Sorts each row by the middle of its neighbours, down and up again a few times. */
function sortRows(nodes: readonly Node[]): number[][] {
  const rows: number[][] = [];
  nodes.forEach((node, place) => (rows[node.row] ??= []).push(place));
  const order = new Float64Array(nodes.length);
  const remember = (row: readonly number[]) => row.forEach((node, place) => { order[node] = place; });
  rows.forEach(remember);

  for (let pass = 0; pass < PASSES; pass++) {
    const isDown = pass % 2 === 0;
    for (const row of isDown ? rows : [...rows].reverse()) {
      const middle = new Map(row.map((node) => {
        const near = isDown ? nodes[node]!.up : nodes[node]!.down;
        const sum = near.reduce((total, other) => total + order[other]!, 0);
        return [node, near.length > 0 ? sum / near.length : order[node]!] as const;
      }));
      row.sort((a, b) => middle.get(a)! - middle.get(b)!);
      remember(row);
    }
  }
  return rows;
}

/** Moves each node towards the middle of its neighbours, as far as its row has space. */
function placeInRows(nodes: Node[], rows: readonly number[][]): void {
  const distance = (a: Node, b: Node) => (a.width + b.width) / 2 + GAP_X;
  for (const row of rows) {
    for (let place = 1; place < row.length; place++) {
      const before = nodes[row[place - 1]!]!;
      const node = nodes[row[place]!]!;
      node.x = before.x + distance(before, node);
    }
  }
  for (let pass = 0; pass < PASSES; pass++) {
    const isDown = pass % 2 === 0;
    for (const row of isDown ? rows : [...rows].reverse()) {
      const wanted = row.map((place) => {
        const node = nodes[place]!;
        const near = isDown ? node.up : node.down;
        if (near.length === 0) return node.x;
        return near.reduce((total, other) => total + nodes[other]!.x, 0) / near.length;
      });
      // Pushed to the right, and pushed to the left: the middle of both keeps the row balanced.
      const right = [...wanted];
      for (let i = 1; i < row.length; i++) {
        right[i] = Math.max(right[i]!, right[i - 1]! + distance(nodes[row[i - 1]!]!, nodes[row[i]!]!));
      }
      const left = [...wanted];
      for (let i = row.length - 2; i >= 0; i--) {
        left[i] = Math.min(left[i]!, left[i + 1]! - distance(nodes[row[i]!]!, nodes[row[i + 1]!]!));
      }
      row.forEach((place, i) => { nodes[place]!.x = (left[i]! + right[i]!) / 2; });
    }
  }
}

function drawChain(chain: readonly number[], nodes: readonly Node[], tops: readonly number[], heights: readonly number[]): Point[] {
  const first = nodes[chain[0]!]!;
  const start = { x: first.x, y: tops[first.row]! + first.height };
  if (chain.length === 1) {
    // Around the right side, back to its own top.
    const side = first.x + first.width / 2 + GAP_X / 2;
    const top = tops[first.row]!;
    return [start, { x: side, y: start.y + 14 }, { x: side, y: top - 14 }, { x: first.x, y: top }].reverse();
  }
  const points = [start];
  for (const place of chain.slice(1, -1)) {
    const node = nodes[place]!;
    points.push({ x: node.x, y: tops[node.row]! }, { x: node.x, y: tops[node.row]! + heights[node.row]! });
  }
  const last = nodes[chain.at(-1)!]!;
  points.push({ x: last.x, y: tops[last.row]! });
  return points;
}

/** The points as a smooth line for SVG. */
export function toPath(points: readonly Point[]): string {
  const [first, ...rest] = points;
  if (!first) return '';
  let path = `M${first.x} ${first.y}`;
  let before = first;
  for (const point of rest) {
    const middle = (before.y + point.y) / 2;
    path += before.x === point.x
      ? `V${point.y}`
      : `C${before.x} ${middle} ${point.x} ${middle} ${point.x} ${point.y}`;
    before = point;
  }
  return path;
}
