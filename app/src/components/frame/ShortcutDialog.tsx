import { useEffect, useRef } from 'react';
import { t } from '../../languages/index.ts';
import { SHORTCUTS } from '../../lib/shortcuts.ts';

/** All keys at one place. */
export function ShortcutDialog({ onClose }: { onClose(): void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return (
    <dialog ref={dialog} aria-label={t('Keys and mouse')} className="wide shortcuts" onClose={onClose}>
      <form method="dialog">
        <h2>{t('Keys and mouse')}</h2>
        <div>
          {SHORTCUTS.map(({ title, rows }) => (
            <section key={title}>
              <h3>{t(title)}</h3>
              <dl>{rows.map(({ keys, title }) => <div key={keys}><dt><kbd>{t(keys)}</kbd></dt><dd>{t(title)}</dd></div>)}</dl>
            </section>
          ))}
        </div>
        <div className="buttons"><button className="main" autoFocus>{t('Close')}</button></div>
      </form>
    </dialog>
  );
}
