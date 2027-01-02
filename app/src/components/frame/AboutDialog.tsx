import { useEffect, useRef } from 'react';
import { version } from '../../../package.json';
import { api } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';

/** Who made the app, and under which licence. */
export function AboutDialog({ onClose }: { onClose(): void }) {
  const { report } = useWorkspace();
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { dialog.current?.showModal(); }, []);
  const open = (site: 'project' | 'author') => { api.openSite(site).catch(report); };
  return (
    <dialog ref={dialog} aria-label="Odin Eye" onClose={onClose}>
      <form method="dialog">
        <h2>Odin Eye {version}</h2>
        <p>{t('Looks inside programs for Windows and Linux, for people who want to understand them.')}</p>
        <h3>{t('Made by')}</h3>
        <p>
          <strong>Salvatore Borlenghi</strong><br />
          {t('Software developer and project analyst')}<br />
          <button type="button" className="link" onClick={() => open('author')}>s-borlenghi.github.io</button>
        </p>
        <p className="muted">{t('Free and open source, under the MIT licence. It comes without any warranty.')}</p>
        <div className="buttons">
          <button type="button" onClick={() => open('project')}>{t('Source code')}</button>
          <button className="main">{t('Close')}</button>
        </div>
      </form>
    </dialog>
  );
}
