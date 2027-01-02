import { useLayoutEffect, useRef, useState } from 'react';
import { Card } from '../components/shared/Card.tsx';
import { PracticeCard } from '../components/frame/PracticePanel.tsx';
import { EXAMPLE, LESSONS, type Part, type Try, WORDS } from '../guide/lessons.ts';
import { TASKS } from '../guide/practice.ts';
import { type Progress, readProgress, storeProgress } from '../guide/progress.ts';
import { t } from '../languages/index.ts';
import { systemOf } from '../lib/system.ts';
import { useWorkspace } from '../state/workspace.ts';

/** Stands before the lessons, and is what new users see first. */
const PRACTICE_LESSON = 'practice';
const isWindows = systemOf(navigator.userAgent) === 'windows';

// Kept while other pages are shown.
let last: { lesson: string; top: number } | undefined;

export function GuidePage() {
  const { overview, busy, openPath, chooseFile, practice } = useWorkspace();
  const isFinished = practice.isSolved && practice.task === TASKS.length - 1;
  const [progress, setProgress] = useState(() => readProgress(PRACTICE_LESSON));
  const top = useRef<HTMLDivElement>(null);
  const change = (part: Partial<Progress>) => {
    const next = { ...progress, ...part };
    setProgress(next);
    storeProgress(next);
  };

  const isPractice = progress.lesson === PRACTICE_LESSON;
  const place = Math.max(0, LESSONS.findIndex(({ id }) => id === progress.lesson));
  const lesson = LESSONS[place]!;
  const next = LESSONS[place + 1];
  // Who comes back from an exercise reads on at the same place.
  useLayoutEffect(() => { top.current!.scrollTop = last?.lesson === progress.lesson ? last.top : 0; }, [progress.lesson]);

  const finish = () => change({
    done: [...new Set([...progress.done, lesson.id])],
    lesson: next?.id ?? lesson.id,
  });

  return (
    <div className="guide">
      <nav aria-label={t('Lessons')}>
        <button aria-current={isPractice ? 'step' : undefined} onClick={() => change({ lesson: PRACTICE_LESSON })}>
          <i className={isFinished ? 'done' : 'star'}>{isFinished ? '✓' : '★'}</i>{t('Practice')}
        </button>
        {LESSONS.map(({ id, title }, number) => (
          <button key={id} aria-current={!isPractice && id === lesson.id ? 'step' : undefined} onClick={() => change({ lesson: id })}>
            <i className={progress.done.includes(id) ? 'done' : ''}>{progress.done.includes(id) ? '✓' : number + 1}</i>
            {t(title)}
          </button>
        ))}
      </nav>
      <div className="scroll" ref={top}
        onScroll={(event) => { last = { lesson: progress.lesson, top: event.currentTarget.scrollTop }; }}>
        {isPractice ? <>
          <PracticeCard />
          <Card title={t('The lessons')}>
            <p>{t('The lessons explain everything behind it, one thing at a time. You can read them before or after the practice.')}</p>
            <div className="buttons"><button onClick={() => change({ lesson: LESSONS[0]!.id })}>{t(LESSONS[0]!.title)}</button></div>
          </Card>
        </> : <>
        <div className="guide-head">
          <span className="muted">{overview ? t('Open file: {name}', { name: overview.name }) : t('No file is open yet.')}</span>
          {isWindows && overview?.path.toLowerCase() !== EXAMPLE.toLowerCase() && (
            <button disabled={!!busy} onClick={() => void openPath(EXAMPLE, 'guide')}>{t('Open notepad for the lessons')}</button>
          )}
          {!isWindows && overview?.name.toLowerCase() !== 'notepad.exe' && (
            <button disabled={!!busy} title={t('Copy it from a Windows computer: {path}', { path: EXAMPLE })}
              onClick={() => void chooseFile('guide')}>{t('Choose your copy of notepad.exe')}</button>
          )}
        </div>
        <Card title={t(lesson.title)} className="lesson">
          <p className="goal">{t(lesson.goal)}</p>
          {lesson.parts.map((part, number) => <PartView key={`${lesson.id} ${number}`} part={part} />)}
          <div className="buttons">
            <button className="main" onClick={finish}>{next ? t('Done. Next: {title}', { title: t(next.title) }) : t('Done')}</button>
          </div>
        </Card>
        </>}
        <Card title={t('Words')}>
          <dl>{WORDS.map(([word, meaning]) => <div key={word}><dt>{t(word)}</dt><dd>{t(meaning)}</dd></div>)}</dl>
        </Card>
      </div>
    </div>
  );
}

function PartView({ part }: { part: Part }) {
  switch (part.kind) {
    case 'text': return <p>{t(part.text)}</p>;
    case 'list': return <ul className="points">{part.items.map((item) => <li key={item}>{t(item)}</li>)}</ul>;
    case 'code': return <pre>{part.text}</pre>;
    case 'image': return (
      <figure>
        <img src={`/guide/${part.name}.webp`} alt={t(part.alt)} loading="lazy"
          width={part.size[0]} height={part.size[1]} />
        <ol>{part.points.map((point) => <li key={point}><span>{t(point)}</span></li>)}</ol>
      </figure>
    );
    case 'table': return (
      <table><tbody>
        {part.rows.map(([name, meaning]) => <tr key={name}><td>{t(name)}</td><td>{t(meaning)}</td></tr>)}
      </tbody></table>
    );
    case 'warning': return <div className="notice">{t(part.text)}</div>;
    case 'try': return <div className="box"><strong>{t('Try it')}</strong><p>{t(part.text)}</p><TryButtons to={part.to} /></div>;
    case 'question': return (
      <details><summary>{t(part.question)}</summary><p>{t(part.answer)}</p></details>
    );
  }
}

function TryButtons({ to }: { to: Try[] }) {
  const { overview, codeAddress, show, setCodeStyle } = useWorkspace();
  if (to.length === 0) return null;
  const open = ({ page, style, go }: Try) => {
    if (style) setCodeStyle(style);
    const address = go === 'start' ? overview?.start ?? codeAddress : codeAddress;
    show(page === 'code' ? { page, address } : { page });
  };
  return (
    <div className="buttons">
      {to.map((target) => (
        <button key={target.title} disabled={!overview} title={overview ? undefined : t('Open a file first')}
          onClick={() => open(target)}>{t(target.title)}</button>
      ))}
    </div>
  );
}
