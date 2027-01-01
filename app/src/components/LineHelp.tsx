import { useMemo } from 'react';
import type { RustLine } from '../api.ts';
import { t } from '../languages/index.ts';
import { explain, hasTable } from '../lib/explain.ts';

/** What a line of the Rust view does, in simple words. */
export function LineHelp({ lines, line }: { lines: RustLine[]; line: RustLine }) {
  const isTable = useMemo(() => hasTable(lines), [lines]);
  const notes = explain(line.text, isTable);
  return notes.length > 0 && (
    <section className="line-help" aria-live="polite">
      <h3>{t('This line')}</h3>
      {notes.map((note) => <p key={note}>{note}</p>)}
    </section>
  );
}
