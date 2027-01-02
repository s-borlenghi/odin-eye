import { type FormEvent, useEffect, useRef, useState } from 'react';
import { api } from '../../api.ts';
import {
  isDone, isRightAnswer, PLACES, PRACTICE, type Situation, type Task, TASKS, whereToLook,
} from '../../guide/practice.ts';
import { t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';

const LOOK_AGAIN = 300;

/** The task of the tutorial. It stays below each page, so that the user can work and read. */
export function PracticePanel() {
  const { overview, practice, changePractice, openPractice, busy } = useWorkspace();
  const { task: place, isSolved } = practice;
  const task = TASKS[place]!;
  const isHere = overview?.path === PRACTICE;
  const isLast = place === TASKS.length - 1;
  const next = () => changePractice(isLast ? { isOpen: false } : { task: place + 1, isSolved: false });

  return (
    <section className="practice" aria-label={t('Practice')}>
      <header>
        <h2><small>{t('Task {number} of {count}', { number: place + 1, count: TASKS.length })}</small> {t(task.title)}</h2>
        <progress max={TASKS.length} value={place + (isSolved ? 1 : 0)} aria-label={t('Practice')} />
        {place > 0 && <button onClick={() => changePractice({ task: place - 1, isSolved: false })}>{t('Task before')}</button>}
        <button onClick={() => changePractice({ isOpen: false })}>{t('Pause')}</button>
      </header>
      {!isHere
        ? <div className="ask"><p>{t('The tasks belong to the practice program, but it is not open.')}</p>
          <button className="main" disabled={!!busy} onClick={() => void openPractice()}>{t('Open the practice program')}</button></div>
        : isSolved
          ? <div className="ask solved" role="status"><p><strong>{t('Right.')}</strong> {t(task.found)}</p>
            <button className="main" autoFocus onClick={next}>{t(isLast ? 'Finish' : 'Next task')}</button></div>
          : <Open key={place} task={task} onSolved={() => changePractice({ isSolved: true })} />}
    </section>
  );
}

/** A task that is not solved yet. */
function Open({ task, onSolved }: { task: Task; onSolved(): void }) {
  const { view, codeStyle, version, report } = useWorkspace();
  const [answer, setAnswer] = useState('');
  const [isWrong, setIsWrong] = useState(false);
  const [isHint, setIsHint] = useState(false);
  const [isShown, setIsShown] = useState(false);
  const { done } = task;

  const solved = useRef(onSolved);
  solved.current = onSolved;
  useEffect(() => {
    let isOld = false;
    const look = async () => {
      const now: Situation = { page: view.page, style: codeStyle };
      if (done.kind === 'open' && view.page === 'code' && view.address !== undefined) {
        now.start = (await api.readFunction(view.address))?.start;
      } else if (done.kind === 'named') {
        now.name = (await api.readFunction(done.start))?.name;
      } else if (done.kind === 'result' && view.page === 'emulator') {
        const machine = await api.readMachine();
        if (machine?.stop?.kind === 'end') now.result = { start: machine.start, value: machine.stop.result.value };
      }
      if (!isOld && isDone(done, now)) solved.current();
    };
    const ask = () => { look().catch(report); };
    ask();
    // The emulator is moved on its own page, which tells nobody.
    const timer = done.kind === 'result' ? setInterval(ask, LOOK_AGAIN) : undefined;
    return () => { isOld = true; clearInterval(timer); };
  }, [done, view, codeStyle, version, report]);

  const check = (isRight: boolean) => { if (isRight) onSolved(); else setIsWrong(true); };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (done.kind === 'answer' && answer.trim()) check(isRightAnswer(done.answers, answer));
  };

  return <>
    <div className="ask">
      <p>{t(task.text)}</p>
      <div className="buttons">
        {done.kind === 'answer' && (
          <form onSubmit={submit}>
            <input aria-label={t('Your answer')} placeholder={t('Your answer')} value={answer} spellCheck={false}
              onChange={(event) => { setAnswer(event.target.value); setIsWrong(false); }} />
            <button className="main">{t('Check')}</button>
          </form>
        )}
        {task.where.length > 0 && <button aria-pressed={isShown} onClick={() => setIsShown(!isShown)}>{t('Show me where')}</button>}
        {!isHint && <button onClick={() => setIsHint(true)}>{t('Hint')}</button>}
      </div>
    </div>
    {done.kind === 'choice' && (
      <div className="choices">{done.options.map((option, number) => (
        <button key={option} onClick={() => check(number === done.right)}>{t(option)}</button>
      ))}</div>
    )}
    {isHint && <p className="muted">{t(task.hint)}</p>}
    {isWrong && <p className="bad" role="alert">{t('Not yet. Look again, or open the hint.')}</p>}
    {isShown && <Pointer at={whereToLook(task, view.page)} />}
  </>;
}

/** A frame around the place to look at. It follows the place, and the mouse goes through it. */
function Pointer({ at }: { at: string[] }) {
  const frame = useRef<HTMLDivElement>(null);
  const places = at.join('\n');
  useEffect(() => {
    let last = 0;
    let wasShown: Element | undefined;
    const follow = () => {
      last = requestAnimationFrame(follow);
      const found = places.split('\n').map((place) => place && document.querySelector(place)).filter((element) => !!element);
      const element = found.at(-1);
      const style = frame.current!.style;
      style.visibility = element ? 'visible' : 'hidden';
      if (!element) return;
      if (element !== wasShown) element.scrollIntoView({ block: 'nearest' });
      wasShown = element;
      const { left, top, width, height } = element.getBoundingClientRect();
      Object.assign(style, { left: `${left - 4}px`, top: `${top - 4}px`, width: `${width + 8}px`, height: `${height + 8}px` });
    };
    follow();
    return () => cancelAnimationFrame(last);
  }, [places]);
  return <div className="pointer" ref={frame} aria-hidden="true" />;
}

/** The way into the tutorial, with what is done so far. */
export function PracticeCard() {
  const { practice, changePractice, openPractice, overview, setName, busy } = useWorkspace();
  const { task, isSolved } = practice;
  const hasBegun = task > 0 || isSolved;
  const isFinished = task === TASKS.length - 1 && isSolved;
  const begin = async () => {
    changePractice({ task: 0, isSolved: false, isOpen: true });
    if (await openPractice()) await setName(PLACES.uncover, '');
  };
  const goOn = () => {
    changePractice({ isOpen: true });
    if (overview?.path !== PRACTICE) void openPractice();
  };
  return (
    <section className="card practice-card">
      <header><h2>{t('Practice: find the secret of a small program')}</h2></header>
      <p>{t('The best way to learn is to do it. {count} short tasks lead you through a program that was made for this. The app shows you where to look, checks what you find, and says what it means. You need no experience, and nothing can go wrong.', { count: TASKS.length })}</p>
      <div className="buttons">
        {hasBegun && !isFinished && <button className="main" disabled={!!busy} onClick={goOn}>{t('Go on with task {number}', { number: task + (isSolved ? 2 : 1) })}</button>}
        <button className={hasBegun && !isFinished ? '' : 'main'} disabled={!!busy} onClick={() => void begin()}>
          {t(hasBegun ? 'Start from the beginning' : 'Start the practice')}
        </button>
        {isFinished && <span className="tag safe">{t('Solved')}</span>}
      </div>
    </section>
  );
}
