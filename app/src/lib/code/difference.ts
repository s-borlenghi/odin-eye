/** The lines of two versions of a function, prepared for the page Compare. */

export type Changed = { change: 'same' | 'removed' | 'added' };
export type FoldedRow<Line> = { kind: 'line'; line: Line } | { kind: 'fold'; count: number };

/** So many lines without a change stay around each change. */
const AROUND = 4;
/** A shorter part is not worth hiding. */
const FEWEST = 3;

/** Hides long parts without a change. Without any change, everything is shown. O(n). */
export function foldSame<Line extends Changed>(lines: Line[], isAll: boolean): FoldedRow<Line>[] {
  const isChanged = lines.some(({ change }) => change !== 'same');
  const all = (part: Line[]) => part.map((line) => ({ kind: 'line' as const, line }));
  if (isAll || !isChanged) return all(lines);
  const rows: FoldedRow<Line>[] = [];
  let first = 0;
  while (first < lines.length) {
    let end = first;
    while (end < lines.length && lines[end]!.change === 'same') end += 1;
    // At the start only the head of the function stays, and at the end nothing has to.
    const from = Math.min(first === 0 ? 1 : first + AROUND, end);
    const to = end === lines.length ? end : Math.max(end - AROUND, from);
    if (to - from >= FEWEST) {
      rows.push(...all(lines.slice(first, from)), { kind: 'fold', count: to - from }, ...all(lines.slice(to, end)));
    } else {
      rows.push(...all(lines.slice(first, end)));
    }
    first = end;
    while (first < lines.length && lines[first]!.change !== 'same') {
      rows.push({ kind: 'line', line: lines[first]! });
      first += 1;
    }
  }
  return rows;
}

/** The first line of the next group of changes, or of the one before. At the end it starts again. */
export function nextChange<Line extends Changed>(rows: FoldedRow<Line>[], now: number, step: 1 | -1): number | undefined {
  const isChange = (place: number) => {
    const row = rows[place];
    return row?.kind === 'line' && row.line.change !== 'same';
  };
  const starts = rows.map((_, place) => place).filter((place) => isChange(place) && !isChange(place - 1));
  if (step === 1) return starts.find((place) => place > now) ?? starts[0];
  return starts.findLast((place) => place < now) ?? starts.at(-1);
}
