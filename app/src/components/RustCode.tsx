import type { FunctionView, RustLine } from '../api.ts';
import { t } from '../languages/index.ts';
import { colourWords } from '../lib/rust.ts';
import { keepText, lineClass, type Range } from '../lib/range.ts';
import { useWorkspace } from '../workspace.ts';
import { LongList } from './LongList.tsx';

type Props = {
  code: FunctionView; lines: RustLine[]; selected: number; range: Range;
  onPick(place: number, more: boolean): void; onFollow(address: number): void;
};

/** The function as Rust. Each line belongs to an instruction, or to none if it only gives order. */
export function RustCode({ code, lines, selected, range, onPick, onFollow }: Props) {
  const { view } = useWorkspace();
  const instructions = new Map(code.lines.map((line) => [line.address, line]));
  return <>
    <p className="rule-hint muted">
      {t('Made by fixed rules. Variables are still registers (rax, ecx) or places on the stack (local_18), and the arguments of calls are guesses. The list shows the exact code. Choose a line to read what it does.')}
    </p>
    <LongList label="Rust" count={lines.length} rowHeight={22} target={selected} again={view} resetKey={code.start}
      row={(place) => {
        const { depth, text, address } = lines[place]!;
        const line = address === null ? undefined : instructions.get(address);
        const target = line?.target ?? null;
        return (
          <div key={place} className={lineClass(place, selected, range)} role="listitem" onMouseDown={keepText}
            onClick={(event) => onPick(place, event.shiftKey)}
            onDoubleClick={() => target !== null && onFollow(target)}>
            <span style={{ paddingLeft: depth * 24 }}>
              {colourWords(text).map(([kind, word], number) => <span key={number} className={kind}>{word}</span>)}
            </span>
            {line?.comment && <span className="comment">// {line.comment}</span>}
          </div>
        );
      }} />
  </>;
}
