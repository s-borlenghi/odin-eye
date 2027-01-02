import { useEffect, useRef, useState } from 'react';
import type { Process } from '../../api.ts';
import { t } from '../../languages/index.ts';

type Props = { running: Process[]; onChoose(process: Process): void; onClose(): void };

/** The programs that run now. Choosing one only opens its file. */
export function ProcessDialog({ running, onChoose, onClose }: Props) {
  const [query, setQuery] = useState('');
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  // A program that runs several times is one file.
  const files = [...new Map(running.map((process) => [process.path.toLowerCase(), process])).values()];
  const wanted = query.trim().toLowerCase();
  const shown = files.filter(({ name, path }) => `${name} ${path}`.toLowerCase().includes(wanted));
  const choose = (process?: Process) => {
    if (!process) return;
    dialog.current?.close();
    onChoose(process);
  };
  return (
    <dialog ref={dialog} aria-label={t('Running programs')} onClose={onClose}>
      <form onSubmit={(event) => { event.preventDefault(); choose(shown[0]); }}>
        <h2>{t('Running programs')}</h2>
        <p className="muted">{t('Odin Eye opens the file of the program. On the page Debugger you can then join the program itself.')}</p>
        <input autoFocus value={query} spellCheck={false} aria-label={t('Search')} placeholder={t('Search')} onChange={(event) => setQuery(event.target.value)} />
        <ul className="recent running">{shown.map((process) => (
          <li key={process.path}><button type="button" onClick={() => choose(process)}><strong>{process.name}</strong><small>{process.path}</small></button></li>
        ))}</ul>
        {shown.length === 0 && <p className="muted">{t('Nothing was found.')}</p>}
        <div className="buttons"><button type="button" onClick={() => dialog.current?.close()}>{t('Cancel')}</button></div>
      </form>
    </dialog>
  );
}
