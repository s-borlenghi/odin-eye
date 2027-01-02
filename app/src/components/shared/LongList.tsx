import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { keep, readKept } from '../../state/kept.ts';
import { scrollTo, seenRows } from '../../lib/visibleRows.ts';

type Props = {
  label: string;
  count: number;
  rowHeight: number;
  row(place: number): ReactNode;
  /** This row is brought into view when it changes. */
  target?: number;
  /** When this changes, the same target is brought into view once more. */
  again?: unknown;
  /** Goes back to the top when it changes. */
  resetKey?: unknown;
  /** Under this name the list remembers how far it was scrolled. */
  name?: string;
  onSeen?(first: number, end: number): void;
};

/** A list of any length. Only the rows that can be seen exist, so drawing it takes O(1) steps. */
export function LongList({ label, count, rowHeight, row, target, again, resetKey, name, onSeen }: Props) {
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

  // Once, as soon as there is something to scroll.
  const isBack = useRef(name === undefined);
  const canScroll = count > 0 && viewHeight > 0;
  useLayoutEffect(() => {
    if (isBack.current || !canScroll) return;
    isBack.current = true;
    const old = readKept<{ resetKey: unknown; top: number }>(`scroll ${name}`);
    if (old && old.resetKey === resetKey) box.current!.scrollTop = old.top;
  }, [canScroll, name, resetKey]);

  useLayoutEffect(() => {
    if (target === undefined || target < 0 || viewHeight === 0) return;
    const element = box.current!;
    const now = seenRows(count, rowHeight, viewHeight, element.scrollTop);
    // A row that can be seen already does not move. The extra rows at both ends do not count.
    if (target > now.first + 8 && target < now.end - 9) return;
    element.scrollTop = scrollTo(target, count, rowHeight, viewHeight);
  }, [target, again, count, rowHeight, viewHeight]);

  const seen = seenRows(count, rowHeight, viewHeight, scrollTop);
  useEffect(() => { onSeen?.(seen.first, seen.end); }, [onSeen, seen.first, seen.end]);

  const rows: ReactNode[] = [];
  for (let place = seen.first; place < seen.end; place++) rows.push(row(place));
  return (
    <div className="long-list" ref={box} role="list" aria-label={label} tabIndex={-1}
      onScroll={({ currentTarget: { scrollTop: top } }) => {
        setScrollTop(top);
        if (name !== undefined && isBack.current) keep(`scroll ${name}`, { resetKey, top });
      }}>
      <div style={{ height: seen.height }}>
        <div style={{ transform: `translateY(${seen.top}px)` }}>{rows}</div>
      </div>
    </div>
  );
}
