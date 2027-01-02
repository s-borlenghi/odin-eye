import { useMemo } from 'react';
import type { FunctionView } from '../../api.ts';
import { keepText, lineClass, type Range } from '../../lib/code/range.ts';
import { t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { CodeText } from './CodeText.tsx';
import { LongList } from '../shared/LongList.tsx';

type Props = { code: FunctionView; selected: number; range: Range; /** The line that the emulator calculates next. */ now?: number;
  /** Addresses where the debugger stops. Only its page shows them. */
  marks?: Set<number>; onMark?(address: number): void;
  onSelect(line: number, more: boolean): void; onFollow(address: number): void };

/** The code from top to bottom. */
export function Listing({ code, selected, range, now, marks, onMark, onSelect, onFollow }: Props) {
  const { full, view, hasBytes } = useWorkspace();
  const firsts = useMemo(() => new Set(code.blocks.map((block) => block.first)), [code]);
  const chosen = code.lines[selected];
  return <>
    <p className="unseen" aria-live="polite">{chosen && [full(chosen.address), ...chosen.parts.map(([, text]) => text), ' ', chosen.note, chosen.comment].join('')}</p>
    <LongList label="Code" count={code.lines.length} rowHeight={22} target={selected} again={view} resetKey={code.start}
      row={(place) => {
        const line = code.lines[place]!;
        return (
          <div key={place} className={lineClass(place, selected, range) + (firsts.has(place) && place > 0 ? ' first' : '') + (place === now ? ' now' : '')} role="listitem" aria-current={place === selected || undefined} data-place={place} data-line={line.address} data-target={line.target ?? undefined}
            onMouseDown={keepText} onClick={(event) => onSelect(place, event.shiftKey)}
            onDoubleClick={() => line.target !== null && onFollow(line.target)}>
            {marks && <button className={marks.has(line.address) ? 'mark on' : 'mark'} tabIndex={-1} aria-pressed={marks.has(line.address)}
              aria-label={t('Breakpoint')} title={t('Breakpoint')} onClick={(event) => { event.stopPropagation(); onMark?.(line.address); }} />}
            <span className="address">{full(line.address)}</span>
            {hasBytes && <span className="bytes">{line.bytes}</span>}
            <CodeText line={line} onFollow={onFollow} />
          </div>
        );
      }} />
  </>;
}
