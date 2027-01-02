/** Several lines of code that were chosen together. Both ends belong to it. */
export type Range = readonly [first: number, last: number];

export const rangeOf = (from: number | undefined, to: number): Range => (
  from === undefined ? [to, to] : [Math.min(from, to), Math.max(from, to)]
);

export function lineClass(place: number, selected: number, [first, last]: Range): string {
  const isChosen = place >= first && place <= last;
  return `line${place === selected ? ' selected' : isChosen ? ' chosen' : ''}`;
}

/** Shift and a click choose lines here. Without this, the browser would also mark the text. */
export function keepText(event: { shiftKey: boolean; preventDefault(): void }) {
  if (event.shiftKey) event.preventDefault();
}

/** The longest instruction, and the longest line of data. */
const LONGEST_LINE = 16;

/** The line that an address is in, or -1. The parts of a function need not stand in order. */
export function lineAt(lines: readonly { address: number }[], address: number): number {
  let best = -1;
  lines.forEach((line, place) => {
    if (line.address > address || address - line.address >= LONGEST_LINE) return;
    if (best < 0 || line.address > lines[best]!.address) best = place;
  });
  return best;
}
