import { type ReactNode, useEffect, useState } from 'react';
import { api, type FunctionView, type Links, type Reference } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { count, kindOfUse, size } from '../../lib/format.ts';
import { useWorkspace } from '../../state/workspace.ts';

type Props = {
  code: FunctionView;
  /** The address whose uses are shown: where the selected line leads, or else the function. */
  subject: { address: number; name: string };
  onRename(): void;
  onCopy(): void;
  /** Opens the function in the emulator, if that knows the processor. */
  onCalculate?(): void;
  /** Opens it in the debugger, if that knows the program. */
  onDebug?(): void;
  /** What the chosen line does, where that is known. */
  help?: ReactNode;
};

/** The panel beside the code: who uses what. */
export function Details({ code, subject, onRename, onCopy, onCalculate, onDebug, help }: Props) {
  const { full, goTo, version, report } = useWorkspace();
  const [references, setReferences] = useState<{ total: number; rows: Reference[] }>();

  useEffect(() => {
    let isOld = false;
    api.readReferences(subject.address)
      .then((found) => { if (!isOld) setReferences(found); }, report);
    return () => { isOld = true; };
  }, [subject.address, version, report]);

  return (
    <div className="details">
      <section>
        <h2 title={code.name}>{code.name}</h2>
        <p className="muted">{full(code.start)} · {size(code.size)} · {t('{count} lines', { count: count(code.lines.length) })}</p>
        {code.isKnown && <p>{t('This function belongs to the C or C++ library of the compiler. The author of the program did not write it, so you can mostly skip it.')}</p>}
        <div className="buttons">
          <button data-tour="rename" onClick={onRename}>{t('Rename')}</button>
          <button title={t('Shift and the arrow keys, or Shift and a click, choose several lines.')} onClick={onCopy}>{t('Copy for an AI')}</button>
          {onCalculate && <button data-tour="calculate" title={t('Calculates the function step by step with values that you choose.')} onClick={onCalculate}>{t('Emulator')}</button>}
          {onDebug && <button title={t('Opens the function in the debugger, which really runs the program after a question.')} onClick={onDebug}>{t('Debugger')}</button>}
        </div>
      </section>
      {help}
      {references && references.total > 0 && <section>
        <h3>{t('Uses of {name}', { name: subject.name })} <small>{count(references.total)}</small></h3>
        <ul>
          {references.rows.map(({ from, name, kind }) => (
            <li key={`${from} ${kind}`}>
              <button title={full(from)} onClick={() => void goTo(from)}><i>{kindOfUse(kind)}</i>{name}</button>
            </li>
          ))}
        </ul>
        <CutNote found={references} />
      </section>}
      {/* The uses of the function itself have its callers already. */}
      {subject.address !== code.start && <LinkList title={t('Called by')} links={code.callers} />}
      <LinkList title={t('Calls')} links={code.callees} />
    </div>
  );
}

/** Says when a list has more rows than are shown. */
export function CutNote({ found: { total, rows } }: { found: { total: number; rows: readonly unknown[] } }) {
  return total > rows.length && <p className="muted">{t('Only the first {count} are shown.', { count: count(rows.length) })}</p>;
}

function LinkList({ title, links }: { title: string; links: Links }) {
  const { goTo, full } = useWorkspace();
  if (links.total === 0) return null;
  return (
    <section>
      <h3>{title} <small>{count(links.total)}</small></h3>
      <ul>
        {links.rows.map(({ address, name }) => (
          <li key={address}><button title={full(address)} data-address={address} onClick={() => void goTo(address)}>{name}</button></li>
        ))}
      </ul>
      <CutNote found={links} />
    </section>
  );
}
