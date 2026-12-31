import { useState } from 'react';
import { count } from '../lib/format.ts';
import { type PageName, useWorkspace } from '../workspace.ts';
import { AboutDialog } from './AboutDialog.tsx';

export function Sidebar() {
  const { overview, view, codeAddress, show } = useWorkspace();
  const [isAbout, setIsAbout] = useState(false);
  const pages: [PageName, string, number?][] = [
    ['overview', 'Overview'],
    ['code', 'Code', overview?.functions],
    ['texts', 'Texts', overview?.texts],
    ['imports', 'Imports', overview?.imports],
    ['exports', 'Exports', overview?.exports],
    ['search', 'Search'],
    ['bytes', 'Bytes'],
    ['assistant', 'Assistant'],
    ['guide', 'Guide'],
  ];
  return (
    <aside>
      <img src="/eye.svg" alt="" />
      <h1>Odin Eye</h1>
      <p className="motto">Look before you run</p>
      <nav>
        {pages.map(([page, title, total]) => (
          <button key={page} disabled={!overview && page !== 'guide'}
            aria-current={(overview || page === 'guide') && page === view.page ? 'page' : undefined}
            onClick={() => show(page === 'code' ? { page, address: codeAddress } : { page })}>
            {title}{total !== undefined && <small>{count(total)}</small>}
          </button>
        ))}
      </nav>
      <button className="about" onClick={() => setIsAbout(true)}>About</button>
      {isAbout && <AboutDialog onClose={() => setIsAbout(false)} />}
    </aside>
  );
}
