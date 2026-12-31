import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { api, type Task } from '../api.ts';
import { Card } from '../components/Card.tsx';
import { currentLanguage, LANGUAGES, t } from '../languages/index.ts';
import { count } from '../lib/format.ts';
import { Talk } from '../lib/talk.ts';
import { useProgram } from '../workspace.ts';

const TASKS: { task: Task; title: string }[] = [
  { task: 'explain', title: 'Explain the function' },
  { task: 'rust', title: 'Write it as Rust' },
  { task: 'name', title: 'Suggest a name' },
  { task: 'program', title: 'Whole program' },
];
const MODELS = [
  ['claude-opus-5-6', 'Claude Opus 5.6 (best)'],
  ['claude-sonnet-5-6', 'Claude Sonnet 5.6 (cheaper)'],
  ['claude-haiku-5-5', 'Claude Haiku 5.5 (cheapest)'],
] as const;

// Kept while other pages are shown: an answer takes a while, and it costs money.
const talk = new Talk();

export function AssistantPage() {
  const { overview: { sha256 }, codeAddress, report } = useProgram();
  const { prompt, answer, isAsking } = useSyncExternalStore(talk.listen, () => talk.about(sha256));
  const [hasKey, setHasKey] = useState<boolean>();
  const [model, setModel] = useState<string>(MODELS[0][0]);

  const checkKey = useCallback(() => { api.hasKey().then(setHasKey, report); }, [report]);
  useEffect(checkKey, [checkKey]);

  const prepare = async (task: Task) => {
    try {
      const text = await api.writePrompt(task, codeAddress ?? null);
      const language = currentLanguage();
      talk.start(sha256, language === 'en' ? text : `${text}\n\nAnswer in this language: ${LANGUAGES[language].title}.`);
      report('');
    } catch (reason) { report(reason); }
  };
  const ask = async () => {
    report('');
    try { await talk.ask(() => api.ask(model, prompt)); } catch (reason) { report(reason); }
  };

  return (
    <div className="scroll">
      <Card title={t('Ask the assistant')}>
        <p className="muted">
          {t('Choose a question. You then see the text and can change it. Only when you press Send does it go to Anthropic, the company behind Claude, together with fixed instructions on how to answer. The file itself is never sent.')}
        </p>
        <div className="buttons">
          {TASKS.map(({ task, title }) => (
            <button key={task} disabled={isAsking || (task !== 'program' && codeAddress === undefined)}
              onClick={() => void prepare(task)}>{t(title)}</button>
          ))}
        </div>
        {prompt && <>
          <textarea value={prompt} spellCheck={false} aria-label={t('What is sent')} rows={14}
            readOnly={isAsking} onChange={(event) => talk.write(event.target.value)} />
          <div className="send">
            <small className="muted">{t('{count} letters will be sent', { count: count(prompt.length) })}</small>
            <select value={model} aria-label={t('Model')} onChange={(event) => setModel(event.target.value)}>
              {MODELS.map(([id, title]) => <option key={id} value={id}>{t(title)}</option>)}
            </select>
            <button className="main" disabled={!hasKey || isAsking || !prompt.trim()} onClick={() => void ask()}>
              {isAsking ? t('Waiting…') : t('Send')}
            </button>
          </div>
          {hasKey === false && <p className="muted">{t('Store an API key below before you can send.')}</p>}
        </>}
      </Card>
      {answer && (
        <Card title={t('Answer')}>
          <p className="muted">{t('An AI wrote this. It can be wrong: compare it with the code.')}</p>
          <div className="answer">{answer}</div>
        </Card>
      )}
      <KeyCard hasKey={hasKey} onChange={checkKey} />
    </div>
  );
}

function KeyCard({ hasKey, onChange }: { hasKey?: boolean; onChange(): void }) {
  const { report } = useProgram();
  const [key, setKey] = useState('');
  const store = async (value: string) => {
    try {
      await api.setKey(value);
      setKey('');
      onChange();
    } catch (reason) { report(reason); }
  };
  return (
    <Card title={t('API key')} action={hasKey && <button onClick={() => void store('')}>{t('Delete the key')}</button>}>
      <p className="muted">
        {hasKey ? t('A key is stored. The password store of your system keeps it, not a file of this app. This page cannot show it again, only replace or delete it.')
          : t('You get a key at platform.claude.com. Each question costs a little. The password store of your system keeps the key, not a file of this app, and it is only sent to Anthropic.')}
      </p>
      <form className="search" onSubmit={(event) => { event.preventDefault(); void store(key); }}>
        <input type="password" value={key} autoComplete="off" aria-label={t('API key')}
          placeholder={hasKey ? t('Replace the key') : t('Paste the key')} onChange={(event) => setKey(event.target.value)} />
        <button disabled={!key.trim()}>{t('Save')}</button>
      </form>
    </Card>
  );
}
