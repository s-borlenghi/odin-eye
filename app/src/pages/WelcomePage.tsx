import { Card } from '../components/Card.tsx';
import { useWorkspace } from '../workspace.ts';

export function WelcomePage() {
  const { recent, busy, chooseFile, openPath } = useWorkspace();
  return (
    <div className="welcome">
      <Card title="Open a program">
        <p className="muted">
          Choose an .exe, .dll or .sys file, or drop it here. It is only read: nothing in it is
          run, and it does not leave this computer.
        </p>
        <button className="main big" disabled={!!busy} onClick={() => void chooseFile()}>Choose a file</button>
      </Card>
      {recent.length > 0 && (
        <Card title="Recent files">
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
      <Card title="Studying malware">
        <p className="muted">
          Keep harmful files in a virtual machine that has no access to your own files or network,
          even though odin-eye does not run them. One wrong double click is enough.
        </p>
      </Card>
    </div>
  );
}
