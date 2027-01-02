import { useEffect, useRef } from 'react';
import { t } from '../../languages/index.ts';

type Props = { name: string; /** How many signs the overview has. */ signs: number; onRun(): void; onClose(): void };

/** Everything else in the app only reads. So nobody may run a program by mistake. */
export function RunDialog({ name, signs, onRun, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return (
    <dialog ref={dialog} onClose={onClose}>
      <form method="dialog" onSubmit={onRun}>
        <h2>{t('Really run {name}?', { name })}</h2>
        <p>{t('The debugger starts this program on your computer. It can do everything that it could do after a double click: change files, use the internet and start other programs. The debugger can stop it, but cannot undo anything.')}</p>
        <p className="warning-text">{t('Never run a file that you do not trust here. Do that only in a virtual machine without network and without your own files.')}</p>
        {signs > 0 && <p className="muted">{t('The overview has {count} signs about this file. Read them first.', { count: signs })}</p>}
        <div className="buttons">
          <button type="button" className="main" autoFocus onClick={() => dialog.current?.close()}>{t('Do not run it')}</button>
          <button>{t('Run it')}</button>
        </div>
      </form>
    </dialog>
  );
}
