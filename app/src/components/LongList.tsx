import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { scrollTo, seenRows } from '../lib/window.ts';

type Props = {
  label: string;
  count: number;
  rowHeight: number;
  row(place: number): ReactNode;
  /** This row is brought into view when it changes. */
  target?: number;
  /** Goes back to the top when it changes. */
  resetKey?: unknown;
  onSeen?(first: number, end: number): void;
};

/** A list of any length. Only the rows that can be seen exist, so drawing it takes O(1) steps. */
export function LongList({ label, count, rowHeight, row, target, resetKey, onSeen }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewHeight, setViewHeight] = useState(0);

  useLayoutEffect(() => {
    const element = box.current!;
    const observer = new ResizeObserver(() => setViewHeight(element.clientHeight));
    observer.observe(element);
    setViewHeight(element.clientHeight);
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => { box.current!.scrollTop = 0; }, [resetKey]);

  useLayoutEffect(() => {
    if (target === undefined || target < 0 || viewHeight === 0) return;
    const element = box.current!;
    const now = seenRows(count, rowHeight, viewHeight, element.scrollTop);
    // A row that can be seen already does not move. The extra rows at both ends do not count.
    if (target > now.first + 8 && target < now.end - 9) return;
    element.scrollTop = scrollTo(target, count, rowHeight, viewHeight);
  }, [target, count, rowHeight, viewHeight]);

  const seen = seenRows(count, rowHeight, viewHeight, scrollTop);
  useEffect(() => { onSeen?.(seen.first, seen.end); }, [onSeen, seen.first, seen.end]);

  const rows: ReactNode[] = [];
  for (let place = seen.first; place < seen.end; place++) rows.push(row(place));
  return (
    <div className="long-list" ref={box} role="list" aria-label={label} tabIndex={-1}
      onScroll={(event) => setScrollTop(event.currentTarget.scrollTop)}>
      <div style={{ height: seen.height }}>
        <div style={{ transform: `translateY(${seen.top}px)` }}>{rows}</div>
      </div>
    </div>
  );
}
