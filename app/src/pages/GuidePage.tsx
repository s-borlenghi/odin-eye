import { useEffect, useRef, useState } from 'react';
import { Card } from '../components/Card.tsx';
import { EXAMPLE, LESSONS, type Part, type Try, WORDS } from '../guide/lessons.ts';
import { type Progress, readProgress, storeProgress } from '../guide/progress.ts';
import { t } from '../languages/index.ts';
import { systemOf } from '../lib/system.ts';
import { useWorkspace } from '../workspace.ts';

const isWindows = systemOf(navigator.userAgent) === 'windows';

export function GuidePage() {
  const { overview, busy, openPath, chooseFile } = useWorkspace();
  const [progress, setProgress] = useState(() => readProgress(LESSONS[0]!.id));
  const top = useRef<HTMLDivElement>(null);
  const change = (part: Partial<Progress>) => {
    const next = { ...progress, ...part };
    setProgress(next);
    storeProgress(next);
  };

  const place = Math.max(0, LESSONS.findIndex(({ id }) => id === progress.lesson));
  const lesson = LESSONS[place]!;
  const next = LESSONS[place + 1];
  useEffect(() => { top.current!.scrollTop = 0; }, [lesson]);

  const finish = () => change({
    done: [...new Set([...progress.done, lesson.id])],
    lesson: next?.id ?? lesson.id,
  });

  return (
    <div className="guide">
      <nav aria-label={t('Lessons')}>
        {LESSONS.map(({ id, title }, number) => (
          <button key={id} aria-current={id === lesson.id ? 'step' : undefined} onClick={() => change({ lesson: id })}>
            <i className={progress.done.includes(id) ? 'done' : ''}>{progress.done.includes(id) ? '✓' : number + 1}</i>
            {t(title)}
          </button>
        ))}
      </nav>
      <div className="scroll" ref={top}>
        <div className="guide-head">
          <div className="switcher" role="group" aria-label={t('How you want to learn')}>
            <button aria-pressed={!progress.withAi} onClick={() => change({ withAi: false })}>{t('Without AI')}</button>
            <button aria-pressed={progress.withAi} onClick={() => change({ withAi: true })}>{t('With AI')}</button>
          </div>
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
          {lesson.parts.map((part, number) => (
            (part.kind !== 'ai' || progress.withAi) && <PartView key={`${lesson.id} ${number}`} part={part} />
          ))}
          <div className="buttons">
            <button className="main" onClick={finish}>{next ? t('Done. Next: {title}', { title: t(next.title) }) : t('Done')}</button>
          </div>
        </Card>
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
        <img src={`/guide/${part.name}.webp`} alt={t(part.alt)} loading="lazy" />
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
    case 'ai': return <div className="box ai"><strong>{t('With AI')}</strong><p>{t(part.text)}</p><TryButtons to={part.to ?? []} /></div>;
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
