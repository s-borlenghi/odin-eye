/** Which rows of a long list can be seen. Only those are drawn, so its length does not matter. */

/** Browsers cannot scroll further than about 33 million pixels. */
const HIGHEST = 15_000_000;
const EXTRA = 8;

export type Seen = {
  /** How high the scrolled area is. */
  height: number;
  first: number;
  /** The place after the last row. */
  end: number;
  /** Where the first row is drawn. */
  top: number;
};

/** Above the highest area, each scrolled pixel stands for more than one. */
function stretch(count: number, rowHeight: number, viewHeight: number): number {
  const full = count * rowHeight;
  const height = Math.min(full, HIGHEST);
  return height > viewHeight ? (full - viewHeight) / (height - viewHeight) : 1;
}

export function seenRows(count: number, rowHeight: number, viewHeight: number, scrollTop: number): Seen {
  const offset = scrollTop * stretch(count, rowHeight, viewHeight);
  const first = Math.max(0, Math.floor(offset / rowHeight) - EXTRA);
  const end = Math.min(count, Math.ceil((offset + viewHeight) / rowHeight) + EXTRA);
  return {
    height: Math.min(count * rowHeight, HIGHEST),
    first,
    end,
    top: scrollTop + first * rowHeight - offset,
  };
}

/** The scroll position that shows a row a little below the top. */
export function scrollTo(row: number, count: number, rowHeight: number, viewHeight: number): number {
  const offset = row * rowHeight - viewHeight / 3;
  const most = Math.max(0, count * rowHeight - viewHeight);
  return Math.min(Math.max(offset, 0), most) / stretch(count, rowHeight, viewHeight);
}
