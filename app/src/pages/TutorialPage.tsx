import { Card } from '../components/shared/Card.tsx';
import { PracticeCard } from '../components/shared/PracticeCard.tsx';
import { CHAPTERS, PRACTICE, TASKS } from '../guide/practice.ts';
import { t } from '../languages/index.ts';
import { useWorkspace } from '../state/workspace.ts';

/** All tasks of the tutorial in their chapters, with what is done. Each one can be opened. */
export function TutorialPage() {
  const { practice, changePractice, openPractice, overview, show, busy } = useWorkspace();
  const open = (task: number) => {
    changePractice({ task, isSolved: false, isOpen: true });
    if (overview?.path === PRACTICE) show({ page: 'overview' });
    else void openPractice();
  };
  return (
    <div className="scroll tutorial">
      <PracticeCard />
      <div className="chapters">
        {CHAPTERS.map(({ title, tasks }, number) => (
          <Card key={title} title={`${number + 1}. ${t(title)}`}>
            <ul>{tasks.map((task) => {
              const place = TASKS.indexOf(task);
              const isSolved = practice.solved.includes(place);
              return (
                <li key={task.title}><button disabled={!!busy} aria-current={place === practice.task ? 'step' : undefined} onClick={() => open(place)}>
                  <i className={isSolved ? 'done' : ''} aria-label={isSolved ? t('Solved') : undefined}>{isSolved ? '✓' : place + 1}</i>{t(task.title)}
                </button></li>
              );
            })}</ul>
          </Card>
        ))}
        <Card title={t('And then?')}>
          <p className="muted">{t('The guide explains everything behind it, one thing at a time. You can read it before or after the tutorial.')}</p>
          <div className="buttons"><button onClick={() => show({ page: 'guide' })}>{t('Open the guide')}</button></div>
        </Card>
      </div>
    </div>
  );
}
