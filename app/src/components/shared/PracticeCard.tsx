import { PLACES, PRACTICE, TASKS } from '../../guide/practice.ts';
import { t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';

/** The way into the tutorial, with what is done so far. */
export function PracticeCard() {
  const { practice, changePractice, openPractice, overview, show, setName, setCodeStyle, busy } = useWorkspace();
  const { task, isSolved, solved } = practice;
  const isFinished = solved.length === TASKS.length;
  const hasBegun = task > 0 || solved.length > 0;
  const begin = async () => {
    changePractice({ task: 0, isSolved: false, solved: [], isGuided: true, isOpen: true });
    setCodeStyle('list');
    if (await openPractice()) await setName(PLACES.uncover, '');
  };
  const goOn = () => {
    changePractice({ isOpen: true, ...(isSolved && TASKS[task + 1] ? { task: task + 1, isSolved: false } : {}) });
    if (overview?.path === PRACTICE) show({ page: 'overview' });
    else void openPractice();
  };
  return (
    <section className="card practice-card">
      <header><h2>{t('Tutorial: find the secret of a small program')}</h2></header>
      <p>{t('The best way to learn is to do it. {count} short tasks lead you step by step through a program that was made for this. The app points to the next place, checks what you find, and says what it means. You need no experience, and nothing can go wrong.', { count: TASKS.length })}</p>
      {hasBegun && <progress max={TASKS.length} value={solved.length} aria-label={t('Tutorial')} />}
      <div className="buttons">
        {hasBegun && !isFinished && <button className="main" disabled={!!busy} onClick={goOn}>{t('Go on')}</button>}
        <button className={hasBegun && !isFinished ? '' : 'main'} disabled={!!busy} onClick={() => void begin()}>
          {t(hasBegun ? 'Start from the beginning' : 'Start the tutorial')}
        </button>
        {isFinished && <span className="tag safe">{t('Solved')}</span>}
      </div>
    </section>
  );
}
