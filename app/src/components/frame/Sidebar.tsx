import { useState } from 'react';
import { t } from '../../languages/index.ts';
import { count } from '../../lib/format.ts';
import { type PageName, useWorkspace } from '../../state/workspace.ts';
import { AboutDialog } from './AboutDialog.tsx';

type Entry = [PageName, string, number?];
const WITHOUT_FILE: PageName[] = ['home', 'tutorial', 'guide'];

/** The pages in the order of the work: get an impression, look inside, and learn how it works. */
export function Sidebar() {
  const { overview, view, codeAddress, show } = useWorkspace();
  const [isAbout, setIsAbout] = useState(false);
  const groups: { title: string; pages: Entry[] }[] = [
    { title: 'The file', pages: [
      ['home', 'Home'],
      ['overview', 'Overview'],
      ['texts', 'Texts', overview?.texts],
      ['imports', 'Imports', overview?.imports],
      ['exports', 'Exports', overview?.exports],
    ] },
    { title: 'Look inside', pages: [
      ['code', 'Code', overview?.functions],
      ['emulator', 'Emulator'],
      ['debugger', 'Debugger'],
      ['search', 'Search'],
      ['bytes', 'Bytes'],
      ['compare', 'Compare'],
    ] },
    { title: 'Help', pages: [['tutorial', 'Tutorial'], ['guide', 'Guide']] },
  ];
  return (
    <aside>
      <img src="/eye.svg" alt="" />
      <h1>Odin Eye</h1>
      <p className="motto">{t('Look before you run')}</p>
      <nav>
        {groups.map(({ title, pages }) => (
          <div key={title} role="group" aria-label={t(title)}>
            <h3>{t(title)}</h3>
            {pages.map(([page, name, total]) => {
              const canOpen = WITHOUT_FILE.includes(page) || !!overview;
              return (
                <button key={page} data-page={page} disabled={!canOpen} aria-current={canOpen && page === view.page ? 'page' : undefined}
                  onClick={() => page !== view.page && show(page === 'code' ? { page, address: codeAddress } : { page })}>
                  {t(name)}{total !== undefined && <small>{count(total)}</small>}
                </button>
              );
            })}
          </div>
        ))}
      </nav>
      <button className="about" onClick={() => setIsAbout(true)}>{t('About')}</button>
      {isAbout && <AboutDialog onClose={() => setIsAbout(false)} />}
    </aside>
  );
}
