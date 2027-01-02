import { useEffect, useRef, useState } from 'react';
import { t } from '../../languages/index.ts';

type Props = {
  title: string; hint: string; value: string;
  onSave(value: string): void; onClose(): void;
};

/** Asks for one line of text. */
export function AskDialog({ title, hint, value, onSave, onClose }: Props) {
  const [text, setText] = useState(value);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  return (
    <dialog ref={dialog} aria-label={title} onClose={onClose}>
      <form method="dialog" onSubmit={() => onSave(text)}>
        <h2>{title}</h2>
        <input autoFocus value={text} spellCheck={false} aria-label={title}
          onFocus={(event) => event.target.select()} onChange={(event) => setText(event.target.value)} />
        <p className="muted">{hint}</p>
        <div className="buttons">
          <button type="button" onClick={() => dialog.current?.close()}>{t('Cancel')}</button>
          <button className="main">{t('Save')}</button>
        </div>
      </form>
    </dialog>
  );
}
