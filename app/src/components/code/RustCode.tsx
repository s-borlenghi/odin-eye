import type { FunctionView, RustLine } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { colourWords } from '../../lib/code/rust.ts';
import { keepText, lineClass, type Range } from '../../lib/code/range.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { LongList } from '../shared/LongList.tsx';

type Props = {
  code: FunctionView; lines: RustLine[]; selected: number; range: Range;
  /** The words that are variables with their ids, and the word whose variable is shown everywhere. */
  variables: ReadonlyMap<string, string>; word?: string; onWord(word: string | undefined): void;
  onPick(place: number, more: boolean): void; onFollow(address: number): void;
};

/** The function as Rust. Each line belongs to an instruction, or to none if it only gives order. */
export function RustCode({ code, lines, selected, range, variables, word, onWord, onPick, onFollow }: Props) {
  const { view } = useWorkspace();
  const instructions = new Map(code.lines.map((line) => [line.address, line]));
  return <>
    <p className="rule-hint muted" title={t('Made by fixed rules. A variable has a name from a known function that uses it (file), or from the register or place on the stack where it is (rax_2, local_18). Arguments of calls are guesses. The list shows the exact code. Choose a line to read what it does.')}>
      {t('Made by fixed rules: names, types and arguments are guesses. Choose a line to read what it does.')}
    </p>
    <LongList label="Rust" count={lines.length} rowHeight={22} target={selected} again={view} resetKey={code.start}
      row={(place) => {
        const { depth, text, address } = lines[place]!;
        const line = address === null ? undefined : instructions.get(address);
        const target = line?.target ?? null;
        const same = word && variables.get(word);

  return (
          <div key={place} className={lineClass(place, selected, range)} role="listitem" data-place={place} data-line={address ?? undefined} data-target={target ?? undefined} onMouseDown={keepText}
            onClick={(event) => {
              const pressed = (event.target as HTMLElement).textContent ?? '';
              onWord(variables.has(pressed) ? pressed : undefined);
              onPick(place, event.shiftKey);
            }}
            onDoubleClick={() => target !== null && onFollow(target)}>
            <span style={{ paddingLeft: depth * 24 }}>
              {colourWords(text).map(([kind, part], number) => (
                <span key={number} className={variables.has(part) ? `variable${variables.get(part) === same ? ' same' : ''}` : kind}>{part}</span>
              ))}
            </span>
            {line?.comment && <span className="comment">// {line.comment}</span>}
          </div>
        );
      }} />
  </>;
}
