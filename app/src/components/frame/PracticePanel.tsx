import { type FormEvent, useEffect, useRef, useState } from 'react';
import { api } from '../../api.ts';
import {
  answerOf, chapterOf, currentStep, isDone, isRightAnswer, PRACTICE, type Situation, type Task, TASKS,
} from '../../guide/practice.ts';
import { t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';

const LOOK_AGAIN = 250;
const SETTLED = 700;

/** The task of the tutorial. It stays below each page, so that the user can work and read. */
export function PracticePanel() {
  const { overview, practice, changePractice, openPractice, show, busy } = useWorkspace();
  const { task: place, isSolved, solved } = practice;
  const task = TASKS[place]!;
  const isHere = overview?.path === PRACTICE;
  const isLast = place === TASKS.length - 1;
  const next = () => {
    if (!isLast) changePractice({ task: place + 1, isSolved: false });
    else { changePractice({ isOpen: false }); show({ page: 'tutorial' }); }
  };

  return (
    <section className="practice" aria-label={t('Tutorial')}>
      <header>
        <h2><small>{t('Task {number} of {count}', { number: place + 1, count: TASKS.length })} · {t(chapterOf(place).title)}</small> {t(task.title)}</h2>
        <progress max={TASKS.length} value={solved.length} aria-label={t('Tutorial')} />
        <button onClick={() => show({ page: 'tutorial' })}>{t('All tasks')}</button>
        <button onClick={() => changePractice({ isOpen: false })}>{t('Pause')}</button>
      </header>
      {!isHere
        ? <div className="ask"><p>{t('The tasks belong to the practice program, but it is not open.')}</p>
          <button className="main" disabled={!!busy} onClick={() => void openPractice()}>{t('Open the practice program')}</button></div>
        : isSolved
          ? <div className="ask solved" role="status"><p><strong>{t('Right.')}</strong> {t(task.found)}</p>
            <button className="main" autoFocus onClick={next}>{t(isLast ? 'Finish' : 'Next task')}</button></div>
          : <Open key={place} task={task} onSkip={next}
            onSolved={() => changePractice({ isSolved: true, solved: [...new Set([...solved, place])] })} />}
    </section>
  );
}

/** A task that is not solved yet. */
function Open({ task, onSolved, onSkip }: { task: Task; onSolved(): void; onSkip(): void }) {
  const { view, codeStyle, version, report, practice, changePractice } = useWorkspace();
  const [answer, setAnswer] = useState('');
  const [isWrong, setIsWrong] = useState(false);
  const [isShown, setIsShown] = useState(false);
  const step = useStep(task);
  const { done, steps } = task;
  const right = answerOf(done);

  const solved = useRef(onSolved);
  solved.current = onSolved;
  useEffect(() => {
    let isOld = false;
    const look = async () => {
      const now: Situation = { page: view.page, style: codeStyle };
      if ((done.kind === 'open' || done.kind === 'style') && view.page === 'code' && view.address !== undefined) {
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
      {steps.length > 0 && (
        <p className="step" role="status">
          <small>{t('Step {number} of {count}', { number: step + 1, count: steps.length })}</small> {t(steps[step]!.text)}
        </p>
      )}
    </div>
    {done.kind === 'choice' && (
      <div className="choices">{done.options.map((option, number) => (
        <button key={option} onClick={() => check(number === done.right)}>{t(option)}</button>
      ))}</div>
    )}
    <div className="buttons">
      {done.kind === 'answer' && (
        <form onSubmit={submit}>
          <input aria-label={t('Your answer')} placeholder={t('Your answer')} value={answer} spellCheck={false}
            onChange={(event) => { setAnswer(event.target.value); setIsWrong(false); }} />
          <button className="main">{t('Check')}</button>
        </form>
      )}
      {right !== undefined && !isShown && <button onClick={() => setIsShown(true)}>{t('Show the answer')}</button>}
      {steps.length > 0 && <button aria-pressed={practice.isGuided} onClick={() => changePractice({ isGuided: !practice.isGuided })}>{t('Show me where')}</button>}
      <button onClick={onSkip}>{t('Skip')}</button>
      {isShown && <p role="status">{t('The answer is: {answer}', { answer: done.kind === 'choice' ? t(right!) : right! })}</p>}
      {isWrong && !isShown && <p className="bad" role="alert">{t('Not yet. Look again, or let the app show the answer.')}</p>}
    </div>
    {practice.isGuided && steps[step] && <Pointer at={steps[step].at} />}
  </>;
}

/** The step to do now. The pages tell nobody what they show, so this looks again and again. */
function useStep({ steps }: Task): number {
  const [step, setStep] = useState(0);
  useEffect(() => {
    const look = () => setStep(currentStep(steps, (place) => !!document.querySelector(place)));
    look();
    const timer = setInterval(look, LOOK_AGAIN);
    return () => clearInterval(timer);
  }, [steps]);
  return step;
}

/** A frame around the place to look at. It follows the place, and the mouse goes through it. */
function Pointer({ at }: { at: string }) {
  const frame = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let last = 0;
    let shown: Element | undefined;
    let since = 0;
    const follow = () => {
      last = requestAnimationFrame(follow);
      const element = document.querySelector(at);
      // The frame can be gone already when this is called for the last time.
      const style = frame.current?.style;
      if (!style) return;
      if (element && element !== shown) since = performance.now();
      shown = element ?? undefined;
      // A list that has just opened still moves to its own line. After that, the user scrolls.
      if (element && performance.now() - since < SETTLED) element.scrollIntoView({ block: 'nearest' });
      const { left, top, width, height } = element?.getBoundingClientRect() ?? new DOMRect();
      const around = element?.parentElement?.closest('.long-list, .details, .scroll, nav')?.getBoundingClientRect();
      const middle = top + height / 2;
      const isSeen = !!element && (!around || (middle > around.top && middle < around.bottom));
      style.visibility = isSeen ? 'visible' : 'hidden';
      if (!isSeen) return;
      Object.assign(style, { left: `${left - 4}px`, top: `${top - 4}px`, width: `${width + 8}px`, height: `${height + 8}px` });
    };
    follow();
    return () => cancelAnimationFrame(last);
  }, [at]);
  return <div className="pointer" ref={frame} aria-hidden="true" />;
}
