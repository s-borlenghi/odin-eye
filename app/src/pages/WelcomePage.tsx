import { useEffect, useState } from 'react';
import { api, type Process } from '../api.ts';
import { Card } from '../components/shared/Card.tsx';
import { PracticeCard } from '../components/shared/PracticeCard.tsx';
import { ProcessDialog } from '../components/shared/ProcessDialog.tsx';
import { TASKS } from '../guide/practice.ts';
import { t } from '../languages/index.ts';
import { offer } from '../lib/menu.ts';
import { useWorkspace } from '../state/workspace.ts';

export function WelcomePage() {
  const { recent, busy, chooseFile, openPath, practice, copy, forget } = useWorkspace();
  const [running, setRunning] = useState<Process[]>([]);
  const [isChoosing, setIsChoosing] = useState(false);
  // Only where there is a debugger.
  useEffect(() => { api.listProcesses().then(setRunning, () => {}); }, [isChoosing]);
  return (
    <div className="welcome">
      <header className="hello">
        <img src="/eye.svg" alt="" />
        <h1>Odin Eye</h1>
        <p className="muted">{t('Look before you run')}</p>
      </header>
      {/* Who has opened nothing yet is new here. */}
      {recent.length === 0 && <PracticeCard />}
      <Card title={t('Open a program')}>
        <p className="muted">
          {t('Choose a program or a library, or drop it here. It can be made for Windows or Linux. It is only read: nothing in it is run, and it does not leave this computer.')}
        </p>
        <div className="buttons">
          <button className="main big" disabled={!!busy} onClick={() => void chooseFile()}>{t('Choose a file')}</button>
          {running.length > 0 && <button className="big" disabled={!!busy} onClick={() => setIsChoosing(true)}>{t('Choose a running program')}</button>}
        </div>
      </Card>
      {recent.length > 0 && (
        <Card title={t('Recent files')}>
          <ul className="recent">
            {recent.map((path) => (
              <li key={path}>
                <button disabled={!!busy} onClick={() => void openPath(path)}
                  onContextMenu={(event) => offer(event, [
                    [{ title: t('Open'), run: () => void openPath(path) }],
                    [{ title: t('Copy the path'), run: () => void copy(path) }, { title: t('Remove from this list'), run: () => forget(path) }],
                  ])}>
                  <strong>{path.split(/[\\/]/).at(-1)}</strong><small>{path}</small>
                </button>
              </li>
            ))}
          </ul>
        </Card>
      )}
      {/* Later the menu is enough. */}
      {recent.length > 0 && practice.solved.length < TASKS.length && <PracticeCard />}
      <p className="muted">
        {t('Keep harmful files in a virtual machine that has no access to your own files or network, even though Odin Eye runs nothing before you ask for it. One wrong double click is enough.')}
      </p>
      {isChoosing && <ProcessDialog running={running} onClose={() => setIsChoosing(false)} onChoose={({ path }) => void openPath(path, 'debugger')} />}
    </div>
  );
}
