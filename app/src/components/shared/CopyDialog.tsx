import { useEffect, useRef, useState } from 'react';
import { currentLanguage, LANGUAGES, t } from '../../languages/index.ts';
import { compose, type Question } from '../../lib/code/ask.ts';
import { count } from '../../lib/format.ts';
import { copyText } from '../../lib/system.ts';
import { useWorkspace } from '../../state/workspace.ts';

type Props = {
  /** What can be copied. The first one is chosen. */
  parts: { title: string; facts: string }[];
  questions: { question: Question | null; title: string }[];
  onClose(): void;
};

/** Writes a question for an AI that the user already has. Nothing is sent from here. */
export function CopyDialog({ parts, questions, onClose }: Props) {
  const { say } = useWorkspace();
  const dialog = useRef<HTMLDialogElement>(null);
  const [part, setPart] = useState(0);
  const [asked, setAsked] = useState(0);
  const write = (part: number, asked: number) => {
    const language = currentLanguage();
    return compose(questions[asked]!.question, parts[part]!.facts, language === 'en' ? undefined : LANGUAGES[language].title);
  };
  const [text, setText] = useState(() => write(0, 0));
  const [failed, setFailed] = useState(false);
  const main = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    main.current?.focus();
  }, []);

  const choose = (part: number, asked: number) => {
    setPart(part);
    setAsked(asked);
    setText(write(part, asked));
  };
  const copy = async () => {
    try {
      await copyText(text);
      say(t('Copied'));
      dialog.current?.close();
    } catch { setFailed(true); }
  };

  return (
    <dialog ref={dialog} aria-label={t('Copy for an AI')} className="wide" onClose={onClose}>
      <form method="dialog" onSubmit={(event) => { event.preventDefault(); void copy(); }}>
        <h2>{t('Copy for an AI')}</h2>
        <p className="muted">{t('Choose what you want to know. Then paste the text into an AI that you already use, such as Claude or ChatGPT.')}</p>
        {parts.length > 1 && (
          <div className="switcher" role="group" aria-label={t('What is copied')}>
            {parts.map(({ title }, place) => (
              <button key={title} type="button" aria-pressed={place === part} onClick={() => choose(place, asked)}>{title}</button>
            ))}
          </div>
        )}
        <div className="switcher" role="group" aria-label={t('The question')}>
          {questions.map(({ title }, place) => (
            <button key={title} type="button" aria-pressed={place === asked} onClick={() => choose(part, place)}>{title}</button>
          ))}
        </div>
        <textarea value={text} spellCheck={false} aria-label={t('The text')} rows={14} onChange={(event) => setText(event.target.value)} />
        {failed && <div className="notice error" role="alert">{t('The text could not be copied.')}</div>}
        <p className="muted">{t('Odin Eye sends nothing. What you paste into an online AI leaves this computer. Its answer can be wrong: compare it with the code.')}</p>
        <div className="buttons">
          <small>{t('{count} letters', { count: count(text.length) })}</small>
          <button type="button" onClick={() => dialog.current?.close()}>{t('Cancel')}</button>
          <button className="main" ref={main} disabled={!text.trim()}>{t('Copy')}</button>
        </div>
      </form>
    </dialog>
  );
}
