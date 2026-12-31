import { useEffect, useState } from 'react';
import { api, type FunctionView, type Link, type Reference } from '../api.ts';
import { t } from '../languages/index.ts';
import { count, kindOfUse, size } from '../lib/format.ts';
import { useWorkspace } from '../workspace.ts';

type Props = {
  code: FunctionView;
  /** The address whose uses are shown: where the selected line leads, or else the function. */
  subject: { address: number; name: string };
  onRename(): void;
};

/** The panel beside the code: who uses what. */
export function Details({ code, subject, onRename }: Props) {
  const { full, goTo, version, report, show } = useWorkspace();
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
        <p className="muted">{full(code.start)} · {size(code.end - code.start)} · {t('{count} lines', { count: count(code.lines.length) })}</p>
        <div className="buttons">
          <button onClick={onRename}>{t('Rename')}</button>
          <button className="main" onClick={() => show({ page: 'assistant' })}>{t('Ask AI')}</button>
        </div>
      </section>
      <section>
        <h3>{t('Uses of {name}', { name: subject.name })} <small>{count(references?.total ?? 0)}</small></h3>
        <ul>
          {references?.rows.map(({ from, name, kind }) => (
            <li key={`${from} ${kind}`}>
              <button title={full(from)} onClick={() => void goTo(from)}><i>{kindOfUse(kind)}</i>{name}</button>
            </li>
          ))}
        </ul>
        {references && references.total > references.rows.length
          && <p className="muted">{t('Only the first {count} are shown.', { count: count(references.rows.length) })}</p>}
      </section>
      <Links title={t('Called by')} links={code.callers} />
      <Links title={t('Calls')} links={code.callees} />
    </div>
  );
}

function Links({ title, links }: { title: string; links: Link[] }) {
  const { goTo, full } = useWorkspace();
  if (links.length === 0) return null;
  return (
    <section>
      <h3>{title} <small>{links.length}</small></h3>
      <ul>
        {links.map(({ address, name }) => (
          <li key={address}><button title={full(address)} onClick={() => void goTo(address)}>{name}</button></li>
        ))}
      </ul>
    </section>
  );
}
