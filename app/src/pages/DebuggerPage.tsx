import { type FormEvent, type MouseEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, type BreakpointView, type Cell, type DebugMove, type DebugView, type FunctionView, type MemoryRow, type Process } from '../api.ts';
import { Listing } from '../components/code/Listing.tsx';
import { MemorySearch } from '../components/code/MemorySearch.tsx';
import { Values } from '../components/code/Values.tsx';
import { AskDialog } from '../components/shared/AskDialog.tsx';
import { RunDialog } from '../components/shared/RunDialog.tsx';
import { t } from '../languages/index.ts';
import { explainDebug } from '../lib/code/debugStops.ts';
import { noteOf } from '../lib/code/knownFunctions.ts';
import { Splitter } from '../components/shared/Splitter.tsx';
import { lineText } from '../lib/code/ask.ts';
import { offer, pressedLine } from '../lib/menu.ts';
import { useKept } from '../state/kept.ts';
import { useProgram } from '../state/workspace.ts';

const MOVES: { how: DebugMove; title: string; hint: string; keys: string }[] = [
  { how: 'step', title: 'Step', hint: 'Runs one instruction. A call leads into the function.', keys: 'F7' },
  { how: 'over', title: 'Step over', hint: 'Runs one instruction. A call is run completely.', keys: 'F8' },
  { how: 'out', title: 'Step out', hint: 'Goes on until this function goes back to where it was called.', keys: 'F10' },
  { how: 'to', title: 'To the line', hint: 'Goes on until the line that you chose.', keys: 'F4' },
  { how: 'run', title: 'Run', hint: 'Goes on until a breakpoint, an error or the end.', keys: 'F9' },
];
/** How often to ask a running program what is new, in milliseconds. */
const PAUSE = 200;
const EVENTS: Record<DebugView['events'][number]['kind'], { title: string }> = {
  library: { title: 'library loaded' }, thread: { title: 'thread started' }, threadEnd: { title: 'thread ended' },
  text: { title: 'message' }, passed: { title: 'error handed over' },
};

/** Runs the open program for real, and stops it where the user wants. */
export function DebuggerPage() {
  const { view, overview, codeAddress, version, full, show, copy, report, setIsDebugging } = useProgram();
  const [now, setNow] = useState<DebugView | null>(null);
  const [read, setRead] = useState<{ of: number; code: FunctionView | null }>();
  const [selected, setSelected] = useState(0);
  const [breakpoints, setBreakpoints] = useState<BreakpointView[]>([]);
  const [given, setGiven] = useKept('debugger arguments', '');
  const [isHidden, setIsHidden] = useKept('debugger hidden', false);
  const [hasAgreed, setHasAgreed] = useKept('debugger agreed', false);
  /** What the user must agree to first: to start the program, or to join this one. */
  const [asking, setAsking] = useState<'start' | Process>();
  const [copies, setCopies] = useState<Process[]>([]);
  const [changed, setChanged] = useState<Cell>();
  const [limited, setLimited] = useState<BreakpointView>();
  const [stopAt, setStopAt] = useState('');
  const [place, setPlace] = useKept('debugger memory', '');
  const [memory, setMemory] = useState<MemoryRow[]>();
  const [newBytes, setNewBytes] = useState('');
  const isBusy = useRef(false);

  const look = useCallback(async (place: string) => {
    setMemory(place.trim() ? await api.lookDebugger(place) : undefined);
  }, []);
  const use = useCallback((next: DebugView | null) => {
    setNow(next);
    setIsDebugging(!!next && !['ended', 'left'].includes(next.state.kind));
  }, [setIsDebugging]);
  /** One question after the other: each answer belongs to the state before it. */
  const ask = async (work: () => Promise<DebugView | null>) => {
    if (isBusy.current) return;
    isBusy.current = true;
    try {
      const next = await work();
      report('');
      use(next);
      if (next && place && !['running', 'ended', 'left'].includes(next.state.kind)) await look(place);
    } catch (reason) { report(reason); } finally {
      isBusy.current = false;
    }
  };

  useEffect(() => {
    let isOld = false;
    api.readDebugger().then((found) => { if (!isOld) use(found); }, report);
    api.readBreakpoints().then((found) => { if (!isOld) setBreakpoints(found); }, report);
    return () => { isOld = true; };
  }, [version, report, use]);
  const isRunning = now?.state.kind === 'running';
  useEffect(() => {
    if (!isRunning) return undefined;
    let isOld = false;
    const timer = setInterval(() => {
      if (isBusy.current) return;
      api.readDebugger().then((found) => { if (!isOld && !isBusy.current) use(found); }, report);
    }, PAUSE);
    return () => { isOld = true; clearInterval(timer); };
  }, [isRunning, report, use]);

  const isPaused = !!now && ['paused', 'watched', 'error'].includes(now.state.kind);
  const here = isPaused ? now.address : undefined;
  const [shown, setShown] = useState(view.address ?? codeAddress);
  /** The user looks at another function while the program stands elsewhere. */
  const [lookedFrom, setLookedFrom] = useState<DebugView>();
  const open = (address: number) => { setShown(address); setLookedFrom(now ?? undefined); };
  useEffect(() => { if (here !== undefined && here !== null) setShown(here); }, [here]);
  useEffect(() => { if (view.address !== undefined) setShown(view.address); }, [view]);
  useEffect(() => {
    if (shown === undefined) return undefined;
    let isOld = false;
    api.readFunction(shown).then((code) => { if (!isOld) setRead({ of: shown, code }); }, report);
    return () => { isOld = true; };
  }, [shown, version, report]);
  const code = read?.code;
  const lineOf = (address?: number | null) => code?.lines.findIndex((line) => line.address === address) ?? -1;
  const next = lineOf(here);
  const first = lineOf(shown);
  useEffect(() => { setSelected(Math.max(next >= 0 ? next : first, 0)); }, [code, next, first, now?.state]);

  const marks = useMemo(() => new Set(breakpoints.flatMap(({ address }) => address ?? [])), [breakpoints]);
  const change = async (place: string, isOn: boolean) => {
    try {
      setBreakpoints(await api.setBreakpoint(place, isOn));
      report('');
      return true;
    } catch (reason) { report(reason); return false; }
  };
  const placeOf = ({ name, address }: BreakpointView) => (address === null ? name : `0x${full(address)}`);
  const limit = async (point: BreakpointView, condition: string) => {
    try {
      setBreakpoints(await api.setCondition(placeOf(point), condition));
      report('');
    } catch (reason) { report(reason); }
  };
  const mark = (address: number) => void change(`0x${full(address)}`, !marks.has(address));

  const line = code?.lines[selected];
  const start = () => void ask(() => api.startDebugger(given, isHidden));
  const begin = () => { if (hasAgreed) start(); else setAsking('start'); };
  const canMove = (how: DebugMove) => isPaused && (how !== 'to' || !!line);
  const go = (how: DebugMove) => {
    if (canMove(how)) void ask(() => api.moveDebugger(how, how === 'to' ? line!.address : null));
  };
  const pause = () => { if (isRunning) void ask(api.pauseDebugger); };
  const stop = () => void ask(async () => { await api.stopDebugger(); return null; });

  const leave = () => void ask(api.leaveDebugger);
  const isOver = !now || ['ended', 'left'].includes(now.state.kind);
  // Programs come and go while the page is open.
  useEffect(() => {
    if (!isOver) return undefined;
    let isOld = false;
    const look = () => api.readCopies().then((found) => { if (!isOld) setCopies(found); }, () => {});
    void look();
    const timer = setInterval(() => void look(), 2000);
    return () => { isOld = true; clearInterval(timer); };
  }, [isOver, version]);

  const onMenu = (event: MouseEvent) => {
    const pressed = pressedLine(event);
    const line = pressed && code?.lines[pressed.place];
    if (!line) return;
    setSelected(pressed.place);
    offer(event, [
      [
        isPaused && { title: t('Go on to this line'), keys: 'F4', run: () => void ask(() => api.moveDebugger('to', line.address)) },
        { title: marks.has(line.address) ? t('Remove the breakpoint') : t('Stop at this line'), keys: 'F2', run: () => mark(line.address) },
        {
          title: t('Stop here only if…'), run: () => {
            const point = breakpoints.find(({ address }) => address === line.address);
            if (point) setLimited(point);
            else void change(`0x${full(line.address)}`, true).then((isSet) => { if (isSet) setLimited({ name: full(line.address), address: line.address, condition: '' }); });
          },
        },
      ],
      [{ title: t('Open in Code'), run: () => show({ page: 'code', address: line.address }) }],
      [
        { title: t('Copy the line'), run: () => void copy(lineText(line, full)) },
        { title: t('Copy the address'), run: () => void copy(full(line.address)) },
      ],
    ], pressed.at);
  };

  // The buttons are switched off while the program runs, and then they lose the keyboard. So the
  // whole window listens.
  const onKey = useRef<(event: KeyboardEvent) => void>(undefined);
  useEffect(() => {
    onKey.current = (event) => {
      if (document.querySelector('dialog[open]')) return;
      const move = MOVES.find(({ keys }) => keys === event.key);
      if (move) go(move.how);
      else if (event.key === 'F12') pause();
      else if (event.key === 'F2') { if (line) mark(line.address); }
      else if (event.target instanceof HTMLInputElement || event.ctrlKey || event.altKey || event.metaKey) return;
      else if (event.key === 'ArrowDown' && code) setSelected(Math.min(selected + 1, code.lines.length - 1));
      else if (event.key === 'ArrowUp') setSelected(Math.max(selected - 1, 0));
      else return;
      event.preventDefault();
    };
  });
  useEffect(() => {
    const listen = (event: KeyboardEvent) => onKey.current?.(event);
    window.addEventListener('keydown', listen);
    return () => window.removeEventListener('keydown', listen);
  }, []);
  const submit = (work: () => void) => (event: FormEvent) => { event.preventDefault(); work(); };

  const isOutside = isPaused && lookedFrom !== now && (here === null || (read?.of === here && next < 0));
  const caller = now?.frames.slice(1).find((frame) => frame.address !== null);
  /** The line that used a watched place. After a jump or a call it stands elsewhere. */
  const before = now?.state.kind === 'watched' ? code?.lines[next - 1] : undefined;
  const text = before?.parts.map(([, text]) => text).join('') ?? '';
  const culprit = /^(j|call|ret)/.test(text) ? '' : text;
  const watch = (place: string, size: number | null, isReadToo: boolean, isOn = true) => void ask(() => api.watchMemory(place, size, isReadToo, isOn));
  const note = now?.call && noteOf(now.call.name);
  return (
    <div className="emulator debugger">
      <div className="code-area" role="group" aria-label={t('Code')} onContextMenu={onMenu}>
        <div className="code-head">
          <h2 title={isOutside ? now.place : code?.name}>{isOutside ? now.place : code?.name ?? t('Debugger')}</h2>
          {!isOver && <div className="buttons">
            {MOVES.map(({ how, title, hint, keys }) => (
              <button key={how} data-move={how} className={how === 'over' ? 'main' : ''} disabled={!canMove(how)} title={`${t(hint)} (${keys})`}
                onClick={() => go(how)}>{t(title)}</button>
            ))}
            <button data-move="pause" disabled={!isRunning} title={`${t('Stops the program where it is now.')} (F12)`} onClick={pause}>{t('Pause')}</button>
            {now.isJoined && <button data-move="leave" title={t('The program runs on without the debugger.')} onClick={leave}>{t('Leave')}</button>}
            <button data-move="stop" title={t('Ends the program and everything that it has started.')} onClick={stop}>{t('End')}</button>
          </div>}
        </div>
        {now && (
          <div className={`state ${now.state.kind === 'error' ? 'crash' : isOver ? 'end' : ''}`} role="status">
            {explainDebug(now.state).map((text) => <p key={text}>{text}</p>)}
            {now.state.kind === 'watched' && <p>{culprit ? <>{t('This instruction did it:')} <code>{culprit}</code></> : t('The instruction that ran just before did it.')}</p>}
            {isPaused && now.lines[0] && <p>{t('Next:')} <code>{now.lines[0].text}</code></p>}
            {now.call && <>
              <p>{t('Calls:')} <code>{now.call.name}</code> {note && <span className="muted">{t(note)}</span>}</p>
              {now.call.arguments.length > 0 && <Values cells={now.call.arguments} />}
            </>}
            {isOutside && <>
              <p className="muted">{t('The program is now in code that is not in the open file, for example in the system.')}</p>
              {caller && <div className="buttons"><button onClick={() => void ask(() => api.moveDebugger('to', caller.address))}>{t('Go on until it is back in {name}', { name: caller.name })}</button></div>}
            </>}
          </div>
        )}
        {isOutside
          ? <div className="outside">{now.lines.map(({ address, text }, place) => (
            <div key={address} className={place === 0 ? 'line now' : 'line'}><span className="address">{address}</span><span>{text}</span></div>
          ))}</div>
          : code ? <Listing code={code} selected={selected} range={[selected, selected]} now={isPaused ? next : undefined}
            marks={marks} onMark={mark} onSelect={setSelected} onFollow={open} />
            : <p className="muted empty">{t('Open a function on the page Code first.')}</p>}
      </div>
      <Splitter panel="values" side="right" />
      <div className="details">
        <section className={isOver ? '' : 'later'}>
          <h2>{isOver ? t('Run this program') : overview.name}</h2>
          <p className="muted">{t('The debugger really runs the program on your computer and stops it where you want. Everywhere else, Odin Eye only reads the file.')}</p>
          <form onSubmit={submit(begin)}>
            <label><span>{t('Arguments')}</span>
              <input value={given} spellCheck={false} placeholder={t('None')} onChange={(event) => setGiven(event.target.value)} />
            </label>
            <label className="check" title={t('Programs can ask the system whether they are debugged. This hides it in the usual places. Some programs still find out.')}>
              <input type="checkbox" checked={isHidden} onChange={(event) => setIsHidden(event.target.checked)} />
              <span>{t('Hide the debugger from the program')}</span>
            </label>
            <div className="buttons">
              <button className={isOver ? 'main' : ''}>{now ? t('Start again') : t('Start')}</button>
              {(here ?? shown) !== undefined && <button type="button" onClick={() => show({ page: 'code', address: here ?? shown })}>{t('Open in Code')}</button>}
            </div>
          </form>
          {isOver && copies.length > 0 && <>
            <p>{t('This program runs already. The debugger can join it:')}</p>
            <ul className="places">{copies.map((copy) => (
              <li key={copy.id}><span title={copy.path}>{copy.name} · {copy.id}</span><button className="link" data-join={copy.id} onClick={() => setAsking(copy)}>{t('Join')}</button></li>
            ))}</ul>
          </>}
          {!isOver && <p className="muted">{t('The program stands at {address} in memory. The code here shows the addresses of the file.', { address: now.base })}</p>}
        </section>
        {isPaused && <>
          <section>
            <h3>{t('Registers')} <small>{t('click to change')}</small></h3>
            <Values cells={now.registers} onChange={(cell) => { if (canChange(cell)) setChanged(cell); }} canChange={canChange} />
          </section>
          <section>
            <h3>{t('Calls')} <small>{t('the newest first')}</small></h3>
            <ul className="places">{now.frames.map(({ name, address }, place) => (
              <li key={place}>{address === null ? <span title={name}>{name}</span> : <button className="link" title={name} onClick={() => open(address)}>{name}</button>}</li>
            ))}</ul>
          </section>
          <section>
            <h3>{t('Stack')}</h3>
            <Values cells={now.stack} />
          </section>
          <section>
            <h3>{t('Memory')}</h3>
            <form onSubmit={submit(() => void look(place).catch(report))}>
              <input aria-label={t('Address or register')} placeholder={t('Address or register')} value={place} spellCheck={false}
                onChange={(event) => setPlace(event.target.value)} />
            </form>
            {memory && (memory.length === 0 ? <p className="muted">{t('Nothing is there.')}</p> : <>
              <pre>{memory.map(({ address, bytes, text }) => `${address}\n  ${bytes.slice(0, 24)} ${text.slice(0, 8)}\n  ${bytes.slice(24)} ${text.slice(8)}`).join('\n')}</pre>
              <form onSubmit={submit(() => void ask(async () => { const next = await api.writeDebugger(place, newBytes); setNewBytes(''); return next; }))}>
                <input aria-label={t('New bytes for this place')} placeholder={t('New bytes for this place')} value={newBytes} spellCheck={false}
                  onChange={(event) => setNewBytes(event.target.value)} />
              </form>
              <div className="buttons">
                <button onClick={() => watch(place, null, false)}>{t('Stop when the program writes here')}</button>
                <button onClick={() => watch(place, null, true)}>{t('Stop when it reads or writes here')}</button>
              </div>
            </>)}
          </section>
        </>}
        {!isOver && <MemorySearch key={now.process} isRunning={isRunning} moment={now} onWatch={watch}
          onOpen={isPaused ? (address) => { setPlace(address); void look(address).catch(report); } : undefined} />}
        <section>
          <h3>{t('Breakpoints')}</h3>
          <p className="muted">{t('The program stops there. Click beside a line of the code, press F2, or write the name of a function of the system.')}</p>
          <form onSubmit={submit(() => void change(stopAt, true).then((isSet) => { if (isSet) setStopAt(''); }))}>
            <input aria-label={t('Stop at')} placeholder="CreateFileW" value={stopAt} spellCheck={false} onChange={(event) => setStopAt(event.target.value)} />
          </form>
          <ul className="places">{breakpoints.map((point) => { const { name, address, condition } = point; return (
            <li key={`${address} ${name}`}>
              {address === null ? <span title={name}>{name}</span> : <button className="link" title={name} onClick={() => open(address)}>{name}</button>}
              <button className="link condition" title={`${t('Stop here only if…')} ${condition}`} onClick={() => setLimited(point)}>{condition || t('always')}</button>
              <button className="link" aria-label={t('Remove')} title={t('Remove')} onClick={() => void change(placeOf(point), false)}>×</button>
            </li>
          ); })}</ul>
          {!isOver && now.watched.length > 0 && <>
            <p className="muted">{t('It also stops when these places in memory are used:')}</p>
            <ul className="places">{now.watched.map(({ address, name, size, isReadToo }) => (
              <li key={address}><span title={`${name} ${address}`}>{name}</span><small>{isReadToo ? t('reading, writing') : t('writing')}</small>
                <button className="link" aria-label={t('Remove')} title={t('Remove')} onClick={() => watch(address, size, isReadToo, false)}>×</button></li>
            ))}</ul>
          </>}
        </section>
        {now && <>
          {!isOver && <details>
            <summary>{t('Threads')} <small>{now.threads.length}</small></summary>
            <ul className="places">{now.threads.map((id) => (
              <li key={id}><button className="link" disabled={!isPaused} aria-current={id === now.thread} onClick={() => void ask(() => api.showThread(id))}>{id}</button></li>
            ))}</ul>
          </details>}
          <details>
            <summary>{t('Libraries')} <small>{now.modules.length}</small></summary>
            <ul className="places">{now.modules.map(({ name, path, base }) => <li key={base}><span title={path}>{name}</span><small>{base}</small></li>)}</ul>
          </details>
          <details>
            <summary>{t('What happened')} <small>{now.events.length}</small></summary>
            <ul className="places">{now.events.map(({ kind, text }, place) => <li key={now.events.length - place}><span title={text}>{text}</span><small>{t(EVENTS[kind].title)}</small></li>)}</ul>
          </details>
        </>}
      </div>
      {asking && <RunDialog name={overview.name} signs={overview.signs.filter(({ level }) => level !== 'note').length} isJoining={asking !== 'start'}
        onClose={() => setAsking(undefined)} onRun={() => {
          if (asking !== 'start') { void ask(() => api.joinDebugger(asking.id, isHidden)); return; }
          setHasAgreed(true);
          start();
        }} />}
      {limited && <AskDialog title={t('Stop here only if…')} value={limited.condition}
        hint={t('For example rcx == 5, u32[rsp+8] > 100 or hits >= 10. Connect several with "and" or "or". If it is empty, it always stops.')}
        onClose={() => setLimited(undefined)} onSave={(value) => void limit(limited, value)} />}
      {changed && <AskDialog title={t('Change {name}', { name: changed.name })} hint={t('A number, for example 5 or 0x1f.')} value={changed.value}
        onClose={() => setChanged(undefined)} onSave={(value) => void ask(() => api.setRegister(changed.name, value))} />}
    </div>
  );
}

/** Flags and decimal numbers are only shown. */
const canChange = ({ name }: Cell) => name !== 'flags' && !name.startsWith('xmm');
