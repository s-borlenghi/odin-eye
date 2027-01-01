import { useState } from 'react';
import { api, type Task } from '../api.ts';
import { Card } from '../components/Card.tsx';
import { currentLanguage, LANGUAGES, t } from '../languages/index.ts';
import { count } from '../lib/format.ts';
import { copyText } from '../lib/system.ts';
import { useProgram } from '../workspace.ts';

const TASKS: { task: Task; title: string }[] = [
  { task: 'explain', title: 'Explain the function' },
  { task: 'rust', title: 'Write it as Rust' },
  { task: 'name', title: 'Suggest a name' },
  { task: 'program', title: 'Whole program' },
];

// Kept while other pages are shown.
let last: { sha256: string; prompt: string } | undefined;

/** Writes a question for an AI that the user chooses. Nothing is sent from here. */
export function AssistantPage() {
  const { overview: { sha256 }, codeAddress, report } = useProgram();
  const [prompt, setPrompt] = useState(last?.sha256 === sha256 ? last.prompt : '');
  const [copied, setCopied] = useState('');

  const change = (next: string) => {
    last = { sha256, prompt: next };
    setPrompt(next);
  };
  const prepare = async (task: Task) => {
    try {
      const text = await api.writePrompt(task, codeAddress ?? null);
      const language = currentLanguage();
      change(language === 'en' ? text : `${text}\n\nAnswer in this language: ${LANGUAGES[language].title}.`);
      report('');
    } catch (reason) { report(reason); }
  };
  const copy = async () => {
    try {
      await copyText(prompt);
      setCopied(prompt);
      report('');
    } catch (reason) { report(reason); }
  };

  return (
    <div className="scroll">
      <Card title={t('Ask an AI')}>
        <p className="muted">
          {t('Choose a question. Odin Eye writes it for you, with the facts about the program. Then copy it and paste it into an AI that you already use, such as Claude or ChatGPT.')}
        </p>
        <div className="buttons">
          {TASKS.map(({ task, title }) => (
            <button key={task} disabled={task !== 'program' && codeAddress === undefined}
              onClick={() => void prepare(task)}>{t(title)}</button>
          ))}
        </div>
        {prompt && <>
          <textarea value={prompt} spellCheck={false} aria-label={t('The question')} rows={18}
            onChange={(event) => change(event.target.value)} />
          <div className="copy">
            <small className="muted">{t('{count} letters', { count: count(prompt.length) })}</small>
            <button className="main" disabled={!prompt.trim()} onClick={() => void copy()}>
              {copied === prompt ? t('Copied') : t('Copy the question')}
            </button>
          </div>
        </>}
        <p className="muted">{t('Odin Eye sends nothing. What you paste into an online AI leaves this computer. Its answer can be wrong: compare it with the code.')}</p>
      </Card>
    </div>
  );
}
