import type { FunctionView, Named, RustLine } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { kindOfId, wordsIn } from '../../lib/code/rust.ts';
import { keepText, lineClass, type Range } from '../../lib/code/range.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { LongList } from '../shared/LongList.tsx';

type Props = {
  code: FunctionView; lines: RustLine[]; selected: number; range: Range;
  /** The words that are variables with their ids, and what was pressed: it is shown everywhere. */
  variables: ReadonlyMap<string, string>; pressed?: Named; onPress(pressed: Named | undefined): void;
  onPick(place: number, more: boolean): void; onFollow(address: number): void;
};

/** The function as Rust. Each line belongs to an instruction, or to none if it only gives order. */
export function RustCode({ code, lines, selected, range, variables, pressed, onPress, onPick, onFollow }: Props) {
  const { view } = useWorkspace();
  const instructions = new Map(code.lines.map((line) => [line.address, line]));
  return <>
    <p className="rule-hint muted" title={t('Made by fixed rules. A variable has a name from a known function that uses it (file), or from the register or place on the stack where it is (rax_2, local_18). Arguments of calls are guesses. The list shows the exact code. Choose a line to read what it does.')}>
      {t('Made by fixed rules: names, types and arguments are guesses. Choose a line to read what it does.')}
    </p>
    <p className="unseen" aria-live="polite">{lines[selected]?.text}</p>
    <LongList label="Rust" count={lines.length} rowHeight={22} target={selected} again={view} resetKey={code.start}
      row={(place) => {
        const { depth, address } = lines[place]!;
        const line = address === null ? undefined : instructions.get(address);
        const target = line?.target ?? null;
  return (
          <div key={place} className={lineClass(place, selected, range)} role="listitem" aria-current={place === selected || undefined} data-place={place} data-line={address ?? undefined} data-target={target ?? undefined} onMouseDown={keepText}
            onClick={(event) => {
              const { textContent, dataset: { id } } = event.target as HTMLElement;
              onPress(id === undefined ? undefined : { word: textContent ?? '', id });
              onPick(place, event.shiftKey);
            }}
            onDoubleClick={() => target !== null && onFollow(target)}>
            <span style={{ paddingLeft: depth * 24 }}>
              {wordsIn(lines[place]!, variables).map(({ kind, word, id }, number) => (
                <span key={number} data-id={id} className={id === undefined ? kind : `${kindOfId(id)}${id === pressed?.id ? ' same' : ''}`}>{word}</span>
              ))}
            </span>
            {line?.comment && <span className="comment">// {line.comment}</span>}
          </div>
        );
      }} />
  </>;
}
