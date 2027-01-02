import { useMemo } from 'react';
import type { FunctionView } from '../../api.ts';
import { keepText, lineClass, type Range } from '../../lib/code/range.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { CodeText } from './CodeText.tsx';
import { LongList } from '../shared/LongList.tsx';

type Props = { code: FunctionView; selected: number; range: Range; /** The line that the emulator calculates next. */ now?: number; onSelect(line: number, more: boolean): void; onFollow(address: number): void };

/** The code from top to bottom. */
export function Listing({ code, selected, range, now, onSelect, onFollow }: Props) {
  const { full, view } = useWorkspace();
  const firsts = useMemo(() => new Set(code.blocks.map((block) => block.first)), [code]);
  return (
    <LongList label="Code" count={code.lines.length} rowHeight={22} target={selected} again={view} resetKey={code.start}
      row={(place) => {
        const line = code.lines[place]!;
        return (
          <div key={place} className={lineClass(place, selected, range) + (firsts.has(place) && place > 0 ? ' first' : '') + (place === now ? ' now' : '')} role="listitem"
            onMouseDown={keepText} onClick={(event) => onSelect(place, event.shiftKey)}
            onDoubleClick={() => line.target !== null && onFollow(line.target)}>
            <span className="address">{full(line.address)}</span>
            <span className="bytes">{line.bytes}</span>
            <CodeText line={line} onFollow={onFollow} />
          </div>
        );
      }} />
  );
}
