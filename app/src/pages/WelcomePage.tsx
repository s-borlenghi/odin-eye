import { Card } from '../components/shared/Card.tsx';
import { PracticeCard } from '../components/shared/PracticeCard.tsx';
import { t } from '../languages/index.ts';
import { useWorkspace } from '../state/workspace.ts';

export function WelcomePage() {
  const { recent, busy, chooseFile, openPath, show } = useWorkspace();
  return (
    <div className="welcome">
      {/* Who has opened nothing yet is new here. */}
      {recent.length === 0 && <PracticeCard />}
      <Card title={t('Open a program')}>
        <p className="muted">
          {t('Choose a program for Windows (.exe, .dll, .sys) or Linux, or drop it here. It is only read: nothing in it is run, and it does not leave this computer.')}
        </p>
        <button className="main big" disabled={!!busy} onClick={() => void chooseFile()}>{t('Choose a file')}</button>
      </Card>
      {recent.length > 0 && (
        <Card title={t('Recent files')}>
          <ul className="recent">
            {recent.map((path) => (
              <li key={path}>
                <button disabled={!!busy} onClick={() => void openPath(path)}>
                  <strong>{path.split(/[\\/]/).at(-1)}</strong><small>{path}</small>
                </button>
              </li>
            ))}
          </ul>
        </Card>
      )}
      {recent.length > 0 && <PracticeCard />}
      <Card title={t('New to reverse engineering?')}
        action={<button onClick={() => show({ page: 'guide' })}>{t('Open the guide')}</button>}>
        <p className="muted">{t('Short lessons that you try on a real program. You need no experience.')}</p>
      </Card>
      <Card title={t('Studying malware')}>
        <p className="muted">
          {t('Keep harmful files in a virtual machine that has no access to your own files or network, even though Odin Eye runs nothing before you ask for it. One wrong double click is enough.')}
        </p>
      </Card>
    </div>
  );
}
