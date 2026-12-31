import { useMemo } from 'react';
import type { FunctionView } from '../api.ts';
import { useWorkspace } from '../workspace.ts';
import { CodeText } from './CodeText.tsx';
import { LongList } from './LongList.tsx';

type Props = { code: FunctionView; selected: number; onSelect(line: number): void; onFollow(address: number): void };

/** The code from top to bottom. */
export function Listing({ code, selected, onSelect, onFollow }: Props) {
  const { full } = useWorkspace();
  const firsts = useMemo(() => new Set(code.blocks.map((block) => block.first)), [code]);
  return (
    <LongList label="Code" count={code.lines.length} rowHeight={22} target={selected} resetKey={code.start}
      row={(place) => {
        const line = code.lines[place]!;
        const names = ['line', firsts.has(place) && place > 0 && 'first', place === selected && 'selected'];
        return (
          <div key={place} className={names.filter(Boolean).join(' ')} role="listitem"
            onClick={() => onSelect(place)}
            onDoubleClick={() => line.target !== null && onFollow(line.target)}>
            <span className="address">{full(line.address)}</span>
            <span className="bytes">{line.bytes}</span>
            <CodeText line={line} onFollow={onFollow} />
          </div>
        );
      }} />
  );
}
