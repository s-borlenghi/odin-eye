import type { FunctionView, RustLine } from '../api.ts';
import { t } from '../languages/index.ts';
import { colourWords } from '../lib/rust.ts';
import { LongList } from './LongList.tsx';

type Props = {
  code: FunctionView; lines: RustLine[]; selected: number;
  onSelect(address: number): void; onFollow(address: number): void;
};

/** The function as Rust. Each line belongs to an instruction, or to none if it only gives order. */
export function RustCode({ code, lines, selected, onSelect, onFollow }: Props) {
  const instructions = new Map(code.lines.map((line) => [line.address, line]));
  return <>
    <p className="rule-hint muted">
      {t('Made by fixed rules, without AI. Variables are still registers (rax, ecx) or places on the stack (local_18), and the arguments of calls are guesses. The list shows the exact code.')}
    </p>
    <LongList label="Rust" count={lines.length} rowHeight={22} target={selected} resetKey={code.start}
      row={(place) => {
        const { depth, text, address } = lines[place]!;
        const line = address === null ? undefined : instructions.get(address);
        const target = line?.target ?? null;
        return (
          <div key={place} className={place === selected ? 'line selected' : 'line'} role="listitem"
            onClick={() => address !== null && onSelect(address)}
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
