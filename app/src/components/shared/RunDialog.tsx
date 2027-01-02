import { useEffect, useRef } from 'react';
import { t } from '../../languages/index.ts';

type Props = {
  name: string;
  /** How many signs the overview has. */
  signs: number;
  /** It runs already, and the debugger only joins. */
  isJoining?: boolean;
  onRun(): void; onClose(): void;
};

/** Everything else in the app only reads. So nobody may run a program by mistake. */
export function RunDialog({ name, signs, isJoining, onRun, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const title = isJoining ? t('Join {name}?', { name }) : t('Really run {name}?', { name });
  return (
    <dialog ref={dialog} aria-label={title} onClose={onClose}>
      <form method="dialog" onSubmit={onRun}>
        <h2>{title}</h2>
        {isJoining ? <>
          <p>{t('The program runs already. The debugger stops it, and can then change it and let it run on. When you leave it or close Odin Eye, it runs on alone.')}</p>
          <p className="warning-text">{t('Save your work in this program first: a wrong change can make it crash. Online games often forbid debuggers and can lock your account.')}</p>
        </> : <>
        <p>{t('The debugger starts this program on your computer. It can do everything that it could do after a double click: change files, use the internet and start other programs. The debugger can stop it, but cannot undo anything.')}</p>
        <p className="warning-text">{t('Never run a file that you do not trust here. Do that only in a virtual machine without network and without your own files.')}</p>
        </>}
        {signs > 0 && <p className="muted">{t('The overview has {count} signs about this file. Read them first.', { count: signs })}</p>}
        <div className="buttons">
          <button type="button" className="main" autoFocus onClick={() => dialog.current?.close()}>{isJoining ? t('Do not join') : t('Do not run it')}</button>
          <button>{isJoining ? t('Join') : t('Run it')}</button>
        </div>
      </form>
    </dialog>
  );
}
