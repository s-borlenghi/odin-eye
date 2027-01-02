import { useLayoutEffect, useState, useSyncExternalStore } from 'react';
import { t } from '../../languages/index.ts';
import { count, size } from '../../lib/format.ts';
import { canCalculate, canDebug, hasDebugger } from '../../lib/tools.ts';
import { type PageName, useWorkspace } from '../../state/workspace.ts';
import { AboutDialog } from './AboutDialog.tsx';
import { Icon } from './Icon.tsx';

const KEY = 'narrow-menu';
/** With very large text there is only room for the symbols. */
const SMALL = matchMedia('(max-width: 800px)');
const watchSmall = (onChange: () => void) => {
  SMALL.addEventListener('change', onChange);
  return () => SMALL.removeEventListener('change', onChange);
};

/** `note` says what is special about a page. */
type Entry = { page: PageName; title: string; total?: number; note?: string; hint?: string; isOff?: boolean };
/** Pages that few people need stand behind "More". */
const RARE: Entry[] = [{ page: 'search', title: 'Search' }, { page: 'bytes', title: 'Bytes' }, { page: 'compare', title: 'Compare' }];

/** The pages in the order of the work: get an impression, look inside, try it, and learn how it works. */
export function Sidebar() {
  const { overview, view, codeAddress, show } = useWorkspace();
  const [isAbout, setIsAbout] = useState(false);
  const [isMore, setIsMore] = useState(false);
  /** Only the symbols, so that the code has more room. */
  const [isChosen, setIsChosen] = useState(() => localStorage.getItem(KEY) === 'yes');
  const isSmall = useSyncExternalStore(watchSmall, () => SMALL.matches);
  const isNarrow = isChosen || isSmall;
  useLayoutEffect(() => {
    document.documentElement.classList.toggle('narrow', isNarrow);
    localStorage.setItem(KEY, isChosen ? 'yes' : 'no');
  }, [isNarrow, isChosen]);
  const nameOf = (title: string, hint?: string) => [isNarrow && t(title), hint && t(hint)].filter(Boolean).join(': ') || undefined;
  const isRare = RARE.some(({ page }) => page === view.page);
  // What cannot be used now is left out.
  const groups: { title: string; pages: Entry[] }[] = [
    { title: 'The file', pages: [
      { page: 'home', title: 'Home' },
      ...(overview ? [
        { page: 'overview', title: 'Overview' },
        { page: 'texts', title: 'Texts', total: overview.texts },
        { page: 'imports', title: 'Imports', total: overview.imports },
        ...(overview.exports > 0 ? [{ page: 'exports', title: 'Exports', total: overview.exports }] : []),
      ] as Entry[] : []),
    ] },
    ...(overview ? [{ title: 'Look inside', pages: [
      { page: 'code', title: 'Code', total: overview.functions },
      ...(isMore || isRare ? RARE : []),
    ] as Entry[] }] : []),
    ...(overview && canCalculate(overview) ? [{ title: 'Try it out', pages: [
      { page: 'emulator', title: 'Emulator', note: 'safe', hint: 'Calculates one function on an invented processor. Nothing runs on this computer.' },
      ...(canDebug(overview) ? [{ page: 'debugger', title: 'Debugger', note: 'runs it', hint: 'Really runs the whole program on this computer, after a question.' }] : []),
      // Who looks for it on another system should learn why it does not work there.
      ...(hasDebugger() ? [] : [{ page: 'debugger', title: 'Debugger', note: 'only on Windows', hint: 'The debugger does not work on this system yet. The emulator does.', isOff: true }]),
    ] as Entry[] }] : []),
    { title: 'Help', pages: [{ page: 'tutorial', title: 'Tutorial' }, { page: 'guide', title: 'Guide' }] },
  ];
  return (
    <aside>
      {overview && <div className="file" title={overview.path}>
        <strong>{overview.name}</strong>
        <small>{overview.system} · {overview.machine} · {size(overview.size)}</small>
      </div>}
      <nav>
        {groups.map(({ title, pages }) => (
          <div key={title} role="group" aria-label={t(title)}>
            <h3>{t(title)}</h3>
            {pages.map(({ page, title, total, note, hint, isOff }) => (
              <button key={page} data-page={page} disabled={isOff} title={nameOf(title, hint)} aria-current={page === view.page ? 'page' : undefined}
                onClick={() => page !== view.page && show(page === 'code' ? { page, address: codeAddress } : { page })}>
                <Icon name={page} /><span>{t(title)}</span>
                {total !== undefined && <small>{count(total)}</small>}
                {note && <small className={page === 'debugger' ? 'real' : 'safe'}>{t(note)}</small>}
              </button>
            ))}
            {title === 'Look inside' && !isRare && (
              <button className="more" title={nameOf(isMore ? 'Less' : 'More')} aria-expanded={isMore} onClick={() => setIsMore(!isMore)}>
                <Icon name="more" /><span>{t(isMore ? 'Less' : 'More')}</span>
              </button>
            )}
          </div>
        ))}
      </nav>
      <div className="foot">
        <button title={nameOf('About')} onClick={() => setIsAbout(true)}><Icon name="about" /><span>{t('About')}</span></button>
        {!isSmall && <button className="fold" title={t(isNarrow ? 'Wide menu' : 'Narrow menu')} aria-label={t(isNarrow ? 'Wide menu' : 'Narrow menu')}
          onClick={() => setIsChosen(!isChosen)}><Icon name="fold" /></button>}
      </div>
      {isAbout && <AboutDialog onClose={() => setIsAbout(false)} />}
    </aside>
  );
}
