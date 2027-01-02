import { useMemo } from 'react';
import type { Named, RustLine } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { explain, hasTable } from '../../lib/code/explain.ts';
import { namedIn } from '../../lib/code/rust.ts';

type Props = {
  lines: RustLine[]; line: RustLine; variables: ReadonlyMap<string, string>;
  /** Gives a variable, a structure or a field another name. */
  onName(named: Named): void;
};

/** What a line of the Rust view does, in simple words. */
export function LineHelp({ lines, line, variables, onName }: Props) {
  const isTable = useMemo(() => hasTable(lines), [lines]);
  const notes = explain(line.text, isTable, line.marks);
  const words = namedIn(line, variables);
  return notes.length > 0 && (
    <section className="line-help" aria-live="polite">
      <h3>{t('This line')}</h3>
      {notes.map((note) => <p key={note}>{note}</p>)}
      {words.length > 0 && <>
        <p>{t('Names in this line. Press one to change it.')}</p>
        <div className="buttons">
          {words.map((named) => <button key={named.id} onClick={() => onName(named)}>{named.word}</button>)}
        </div>
      </>}
    </section>
  );
}
