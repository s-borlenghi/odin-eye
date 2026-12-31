import { useCallback, useEffect, useState } from 'react';
import { api, type Task } from '../api.ts';
import { Card } from '../components/Card.tsx';
import { count } from '../lib/format.ts';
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

export function AssistantPage() {
  const { codeAddress, report } = useProgram();
  const [hasKey, setHasKey] = useState<boolean>();
  const [prompt, setPrompt] = useState('');
  const [answer, setAnswer] = useState('');
  const [isAsking, setIsAsking] = useState(false);
  const [model, setModel] = useState<string>(MODELS[0][0]);

  const checkKey = useCallback(() => { api.hasKey().then(setHasKey, report); }, [report]);
  useEffect(checkKey, [checkKey]);

  const prepare = async (task: Task) => {
    try {
      setPrompt(await api.writePrompt(task, codeAddress ?? null));
      setAnswer('');
      report('');
    } catch (reason) { report(reason); }
  };
  const ask = async () => {
    setIsAsking(true);
    setAnswer('');
    report('');
    try { setAnswer(await api.ask(model, prompt)); } catch (reason) { report(reason); } finally { setIsAsking(false); }
  };

  return (
    <div className="scroll">
      <Card title="Ask the assistant">
        <p className="muted">
          Choose a question. You then see the text and can change it. Only when you press Send does
          it go to Anthropic, the company behind Claude, together with fixed instructions on how to
          answer. The file itself is never sent.
        </p>
        <div className="buttons">
          {TASKS.map(({ task, title }) => (
            <button key={task} disabled={isAsking || (task !== 'program' && codeAddress === undefined)}
              onClick={() => void prepare(task)}>{title}</button>
          ))}
        </div>
        {prompt && <>
          <textarea value={prompt} spellCheck={false} aria-label="What is sent" rows={14}
            onChange={(event) => setPrompt(event.target.value)} />
          <div className="send">
            <small className="muted">{count(prompt.length)} letters will be sent</small>
            <select value={model} aria-label="Model" onChange={(event) => setModel(event.target.value)}>
              {MODELS.map(([id, title]) => <option key={id} value={id}>{title}</option>)}
            </select>
            <button className="main" disabled={!hasKey || isAsking || !prompt.trim()} onClick={() => void ask()}>
              {isAsking ? 'Waiting…' : 'Send'}
            </button>
          </div>
          {hasKey === false && <p className="muted">Store an API key below before you can send.</p>}
        </>}
      </Card>
      {answer && (
        <Card title="Answer">
          <p className="muted">An AI wrote this. It can be wrong: compare it with the code.</p>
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
    <Card title="API key" action={hasKey && <button onClick={() => void store('')}>Delete the key</button>}>
      <p className="muted">
        {hasKey ? 'A key is stored. The password store of your system keeps it, not a file of this app. This page cannot show it again, only replace or delete it.'
          : 'You get a key at platform.claude.com. Each question costs a little. The password store of your system keeps the key, not a file of this app, and it is only sent to Anthropic.'}
      </p>
      <form className="search" onSubmit={(event) => { event.preventDefault(); void store(key); }}>
        <input type="password" value={key} autoComplete="off" aria-label="API key"
          placeholder={hasKey ? 'Replace the key' : 'Paste the key'} onChange={(event) => setKey(event.target.value)} />
        <button disabled={!key.trim()}>Save</button>
      </form>
    </Card>
  );
}
