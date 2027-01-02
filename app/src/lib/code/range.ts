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
