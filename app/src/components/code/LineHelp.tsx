import { useMemo } from 'react';
import type { RustLine } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { explain, hasTable } from '../../lib/code/explain.ts';
import { variablesIn } from '../../lib/code/rust.ts';

type Props = {
  lines: RustLine[]; line: RustLine; variables: ReadonlyMap<string, string>;
  /** Gives a variable another name. */
  onName(word: string): void;
};

/** What a line of the Rust view does, in simple words. */
export function LineHelp({ lines, line, variables, onName }: Props) {
  const isTable = useMemo(() => hasTable(lines), [lines]);
  const notes = explain(line.text, isTable);
  const words = variablesIn(line.text, variables);
  return notes.length > 0 && (
    <section className="line-help" aria-live="polite">
      <h3>{t('This line')}</h3>
      {notes.map((note) => <p key={note}>{note}</p>)}
      {words.length > 0 && <>
        <p>{t('Variables in this line. Press one to give it a name.')}</p>
        <div className="buttons">
          {words.map((word) => <button key={word} onClick={() => onName(word)}>{word}</button>)}
        </div>
      </>}
    </section>
  );
}
