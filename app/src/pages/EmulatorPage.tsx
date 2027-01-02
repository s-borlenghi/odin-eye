import { type FormEvent, type KeyboardEvent, type MouseEvent, useCallback, useEffect, useRef, useState } from 'react';
import { api, type FunctionView, type MachineView, type MemoryRow, type Move } from '../api.ts';
import { Listing } from '../components/code/Listing.tsx';
import { Values } from '../components/code/Values.tsx';
import { Splitter } from '../components/shared/Splitter.tsx';
import { lineText } from '../lib/code/ask.ts';
import { offer, pressedLine } from '../lib/menu.ts';
import { useKept } from '../state/kept.ts';
import { t } from '../languages/index.ts';
import { count } from '../lib/format.ts';
import { explainStop } from '../lib/code/stops.ts';
import { noteOf } from '../lib/code/knownFunctions.ts';
import { useProgram } from '../state/workspace.ts';

const MOVES: { how: Move; title: string; hint: string; keys: string }[] = [
  { how: 'back', title: 'Back', hint: 'Takes the last step back.', keys: 'F6' },
  { how: 'step', title: 'Step', hint: 'Calculates one instruction. A call leads into the function.', keys: 'F7' },
  { how: 'over', title: 'Step over', hint: 'Calculates one instruction. A call is calculated completely.', keys: 'F8' },
  { how: 'out', title: 'Step out', hint: 'Goes on until this function goes back to where it was called.', keys: 'F10' },
  { how: 'to', title: 'To the line', hint: 'Goes on until the line that you chose.', keys: 'F4' },
  { how: 'run', title: 'Run', hint: 'Goes on until the end, a question or a crash.', keys: 'F9' },
];
const FIRST_ARGUMENTS = ['', '', '', ''];

/** Calculates a function step by step, with real values. */
export function EmulatorPage() {
  const { view, overview, codeAddress, version, full, show, copy, report } = useProgram();
  const [machine, setMachine] = useState<MachineView | null>();
  const [code, setCode] = useState<FunctionView | null>();
  const [selected, setSelected] = useState(0);
  const [given, setGiven] = useKept('emulator arguments', FIRST_ARGUMENTS);
  const [answer, setAnswer] = useState('0');
  const [place, setPlace] = useKept('emulator memory', '');
  const [memory, setMemory] = useState<MemoryRow[]>();
  const isBusy = useRef(false);
  const area = useRef<HTMLDivElement>(null);

  // The code page asks for a function. Otherwise the machine is still as it was.
  const wanted = view.address;
  useEffect(() => {
    let isOld = false;
    api.readMachine().then((found) => {
      if (!isOld) setMachine(wanted === undefined || found?.start === wanted ? found : null);
    }, report);
    return () => { isOld = true; };
  }, [wanted, version, report]);

  const start = machine?.start ?? wanted ?? codeAddress;
  // While a Windows function or something outside of the file is shown, the last function stays.
  const here = machine ? machine.address : start;
  const [shown, setShown] = useState(start);
  useEffect(() => { if (here !== null && here !== undefined) setShown(here); }, [here]);
  useEffect(() => {
    if (shown === undefined) return undefined;
    let isOld = false;
    api.readFunction(shown).then((found) => { if (!isOld) setCode(found); }, report);
    return () => { isOld = true; };
  }, [shown, version, report]);
  const now = code?.lines.findIndex((line) => line.address === here) ?? -1;
  useEffect(() => { if (now >= 0) setSelected(now); }, [code, now, machine]);

  const look = useCallback(async (place: string) => {
    if (!place.trim()) { setMemory(undefined); return; }
    setMemory(await api.lookMachine(place));
  }, []);

  /** One question after the other: each answer belongs to the values before it. */
  const ask = async (work: () => Promise<MachineView>) => {
    if (isBusy.current) return;
    isBusy.current = true;
    try {
      const next = await work();
      report('');
      setMachine(next);
      setAnswer('0');
      if (place) await look(place);
    } catch (reason) { report(reason); } finally {
      isBusy.current = false;
    }
  };
  const begin = () => { if (start !== undefined) void ask(() => api.startMachine(start, given)); };
  const line = code?.lines[selected];
  const canMove = (how: Move) => !!machine && (how === 'back' ? machine.canGoBack : !machine.stop && (how !== 'to' || !!line));
  const go = (how: Move) => {
    if (canMove(how)) void ask(() => api.moveMachine(how, how === 'to' ? line!.address : null));
  };

  const onKey = (event: KeyboardEvent) => {
    const move = MOVES.find(({ keys }) => keys === event.key);
    if (move) go(move.how);
    else if (event.target !== area.current) return;
    else if (event.key === 'ArrowDown' && code) setSelected(Math.min(selected + 1, code.lines.length - 1));
    else if (event.key === 'ArrowUp') setSelected(Math.max(selected - 1, 0));
    else return;
    event.preventDefault();
  };
  const onMenu = (event: MouseEvent) => {
    const pressed = pressedLine(event);
    const line = pressed && code?.lines[pressed.place];
    if (!line) return;
    setSelected(pressed.place);
    offer(event, [
      [machine && !machine.stop && { title: t('Go on to this line'), keys: 'F4', run: () => void ask(() => api.moveMachine('to', line.address)) }],
      [{ title: t('Open in Code'), run: () => show({ page: 'code', address: line.address }) }],
      [
        { title: t('Copy the line'), run: () => void copy(lineText(line, full)) },
        { title: t('Copy the address'), run: () => void copy(full(line.address)) },
      ],
    ], pressed.at);
  };
  const submit = (work: () => void) => (event: FormEvent) => { event.preventDefault(); work(); };

  if (overview.machine === 'ARM64') return <p className="muted empty">{t('The emulator only knows the processors of Intel and AMD.')}</p>;
  if (start === undefined) return <p className="muted empty">{t('Open a function on the page Code first.')}</p>;
  const stop = machine?.stop;
  const note = stop?.kind === 'question' ? noteOf(stop.name) : undefined;
  return (
    <div className="emulator" onKeyDown={onKey}>
      <div className="code-area" role="group" aria-label={t('Code')} data-start={start} ref={area} tabIndex={0} onContextMenu={onMenu}>
        <div className="code-head">
          <h2 title={code?.name}>{code?.name ?? t('Emulator')}</h2>
          {machine && <div className="buttons">
            {MOVES.map(({ how, title, hint, keys }) => (
              <button key={how} data-move={how} className={how === 'step' ? 'main' : ''} disabled={!canMove(how)} title={`${t(hint)} (${keys})`}
                onClick={() => go(how)}>{t(title)}</button>
            ))}
          </div>}
        </div>
        {machine && (
          <div className={`state ${stop?.kind ?? ''}`} role="status">
            {stop ? explainStop(stop).map((text) => <p key={text}>{text}</p>) : <p>{t('Next:')} <code>{machine.line ?? ''}</code></p>}
            {stop?.kind === 'crash' && machine.line && <p><code>{machine.line}</code></p>}
            {stop?.kind === 'question' && <>
              {note && <p className="muted">{t(note)}</p>}
              <Values cells={stop.arguments} />
              <form onSubmit={submit(() => void ask(() => api.answerMachine(answer)))}>
                <input aria-label={t('Result')} value={answer} spellCheck={false} onChange={(event) => setAnswer(event.target.value)} />
                <button className="main">{t('Go on with this result')}</button>
              </form>
            </>}
          </div>
        )}
        {code && <Listing code={code} selected={selected} range={[selected, selected]} now={machine ? now : undefined}
          onSelect={setSelected} onFollow={(address) => show({ page: 'code', address })} />}
      </div>
      <Splitter panel="values" side="right" />
      <div className="details">
        <section className={machine ? 'later' : ''}>
          <h2>{machine ? machine.name : t('Calculate this function')}</h2>
          <p className="muted">{t('An invented processor calculates the code with values that you choose. Nothing runs on your computer, and the code reaches no files, no internet and no other programs.')}</p>
          <form onSubmit={submit(begin)}>
            {given.map((value, number) => (
              <label key={number}><span>{t('Argument {number}', { number: number + 1 })}</span>
                <input value={value} placeholder="0" spellCheck={false}
                  onChange={(event) => setGiven(given.map((old, place) => (place === number ? event.target.value : old)))} />
              </label>
            ))}
            <p className="muted">{t('A number (5 or 0x1f), a text ("abc"), or a text with two bytes for each letter (L"abc").')}</p>
            <div className="buttons">
              <button className={machine ? '' : 'main'}>{machine ? t('Start again') : t('Start')}</button>
              <button type="button" onClick={() => show({ page: 'code', address: here ?? start })}>{t('Open in Code')}</button>
            </div>
          </form>
        </section>
        {machine && <>
          <section>
            <h3>{t('Registers')} <small>{t('{count} steps', { count: count(machine.steps) })}</small></h3>
            <Values cells={machine.registers} />
          </section>
          <section>
            <h3>{t('Stack')}</h3>
            <Values cells={machine.stack} />
          </section>
          <section>
            <h3>{t('Memory')}</h3>
            <form onSubmit={submit(() => void look(place).catch(report))}>
              <input aria-label={t('Address or register')} placeholder={t('Address or register')} value={place} spellCheck={false}
                onChange={(event) => setPlace(event.target.value)} />
            </form>
            {memory && (memory.length === 0 ? <p className="muted">{t('Nothing is there.')}</p> : (
              <pre>{memory.map(({ address, bytes, text }) => `${address}\n  ${bytes.slice(0, 24)} ${text.slice(0, 8)}\n  ${bytes.slice(24)} ${text.slice(8)}`).join('\n')}</pre>
            ))}
          </section>
        </>}
        {!machine && <details>
          <summary>{t('Good to know')}</summary>
          <p className="muted">{t('Values that nobody has set are 0. The program has just been loaded: what its other functions do first is missing. Functions of the system ask you for their result, except a few simple ones.')}</p>
          <p className="muted">{t('Starts at {address}', { address: full(start) })}</p>
        </details>}
      </div>
    </div>
  );
}
