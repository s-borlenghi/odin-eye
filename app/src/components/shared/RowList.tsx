import { type ReactNode, useCallback, useEffect, useState } from 'react';
import { api, type ListName, type Order, type Row } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { count } from '../../lib/format.ts';
import { useKept } from '../../state/kept.ts';
import { useChunks } from '../../state/useChunks.ts';
import { type MenuGroups, offer } from '../../lib/menu.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { LongList } from './LongList.tsx';

const WAIT = 150;
const ROW_HEIGHT = 28;

type Props = {
  list: ListName;
  /** Titles of the columns; those with an order can be sorted. */
  columns: { title: string; order?: Order }[];
  className: string;
  /** A box that leaves out the rows that are mostly not interesting. */
  short?: { title: string; hint: string };
  cells(row: Row): ReactNode;
  isCurrent?(row: Row): boolean;
  onOpen(row: Row): void;
  /** What a right click on a row offers. */
  menu(row: Row): MenuGroups;
};

/** One of the long lists, with a filter and columns that can be sorted. */
export function RowList({ list, columns, className, short, cells, isCurrent, onOpen, menu }: Props) {
  const { version, report } = useWorkspace();
  const [text, setText] = useKept(`${list} filter`, '');
  const [query, setQuery] = useState(text);
  const [order, setOrder] = useKept<Order>(`${list} order`, 'place');
  const [backwards, setBackwards] = useKept(`${list} backwards`, false);
  const [isShort, setIsShort] = useKept(`${list} short`, false);
  const [numbers, setNumbers] = useState<number[]>();

  useEffect(() => {
    const timer = setTimeout(() => setQuery(text), WAIT);
    return () => clearTimeout(timer);
  }, [text]);

  useEffect(() => {
    let isOld = false;
    api.findRows(list, query, order, backwards, isShort)
      .then((found) => { if (!isOld) setNumbers(found); }, report);
    return () => { isOld = true; };
  }, [list, query, order, backwards, isShort, version, report]);

  const read = useCallback((first: number, length: number) => (
    api.readRows(list, (numbers ?? []).slice(first, first + length))
  ), [list, numbers]);
  const { get, want } = useChunks(numbers?.length ?? 0, read, report);

  const sort = (next: Order) => {
    // Most uses and biggest sizes first, names from A.
    setBackwards(next === order ? !backwards : next === 'uses' || next === 'size');
    setOrder(next);
  };

  return (
    <div className={`row-list ${className}`}>
      <div className="filter">
        <input value={text} spellCheck={false} placeholder={t('Filter')} aria-label={t('Filter')}
          onChange={(event) => setText(event.target.value)} />
        <small>{numbers ? count(numbers.length) : '…'}</small>
      </div>
      {short && <label className="own" title={short.hint}>
        <input type="checkbox" checked={isShort} onChange={(event) => setIsShort(event.target.checked)} />{short.title}
      </label>}
      <div className="row head">
        {columns.map(({ title, order: mine }) => (mine
          ? <button key={title} onClick={() => sort(mine)}>
            {title}{mine === order && (backwards ? ' ▾' : ' ▴')}
          </button>
          : <span key={title}>{title}</span>))}
      </div>
      {numbers?.length === 0
        ? <p className="muted empty">{query || isShort ? t('Nothing contains this.') : t('The file has none.')}</p>
        : <LongList label={list} name={list} count={numbers?.length ?? 0} rowHeight={ROW_HEIGHT}
          resetKey={`${query} ${order} ${backwards} ${isShort}`} onSeen={want} row={(place) => {
            const row = get(place);
            return (
              <button key={place} className="row" role="listitem" data-address={row?.address ?? undefined} disabled={!row} aria-disabled={row?.address === null || undefined}
                aria-current={(row && isCurrent?.(row)) || undefined} onClick={() => row && row.address !== null && onOpen(row)}
                onContextMenu={(event) => row && offer(event, menu(row))}>
                {row && cells(row)}
              </button>
            );
          }} />}
    </div>
  );
}
