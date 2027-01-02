import { useEffect, useState } from 'react';
import { t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { ShortcutDialog } from './ShortcutDialog.tsx';

const HELP: Partial<Record<string, string>> = {
  code: 'Enter follow · Space next view · N name · ; comment · Shift choose more · Ctrl+C copy',
  emulator: 'F7 step · F8 step over · F10 step out · F4 to the line · F9 run · F6 back',
  debugger: 'F7 step · F8 step over · F10 step out · F4 to the line · F9 run · F12 pause · F2 breakpoint',
  bytes: 'Go to an address with Ctrl+G',
};

/** The bar below every page: what is going on, and which keys help here. */
export function StatusBar() {
  const { overview, busy, view, message, isDebugging } = useWorkspace();
  const [isHelping, setIsHelping] = useState(false);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'F1' && !document.querySelector('dialog[open]')) setIsHelping(true);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  return <>
    <footer>
      <p role="status">{busy || message || (overview ? '' : t('No file is open.'))}</p>
      {busy ? <div className="bar"><div /></div> : overview && <>
        {HELP[view.page] && <span className="keys" title={t(HELP[view.page]!)}>{t(HELP[view.page]!)}</span>}
        <span className="tag">{overview.machine}</span>
      </>}
      <button className="link" onClick={() => setIsHelping(true)}>{t('All keys')} (F1)</button>
      {isDebugging
        ? <span className="tag running" title={t('You started the program in the debugger. It really runs on this computer.')}>{t('the program runs')}</span>
        : <span className="tag safe" title={t('The file is only read. Nothing in it is run.')}>{t('read only')}</span>}
    </footer>
    {isHelping && <ShortcutDialog onClose={() => setIsHelping(false)} />}
  </>;
}
