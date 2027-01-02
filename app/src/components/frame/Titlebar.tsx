import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useRef, useState } from 'react';
import { t } from '../../languages/index.ts';
import { isShortcut, SYSTEM } from '../../lib/system.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { LanguageMenu } from './LanguageMenu.tsx';
import { TextSize } from './TextSize.tsx';

/** macOS draws its own three buttons at the left. */
const isMac = SYSTEM === 'mac';

/** Moves the window and holds its buttons. */
export function Titlebar() {
  const { overview, canGoBack, canGoForward, goBack, goForward } = useWorkspace();
  const appWindow = getCurrentWindow();
  return (
    <div className={isMac ? 'titlebar mac' : 'titlebar'} data-tauri-drag-region>
      <span className="brand" data-tauri-drag-region>
        <img src="/eye.svg" alt="" /><span>Odin Eye</span>
      </span>
      <button className="icon" aria-label={t('Back')} title={t('Back (Alt+Left)')} disabled={!canGoBack}
        onClick={goBack}><Symbol path="M10 5H1M5 1 1 5l4 4" /></button>
      <button className="icon" aria-label={t('Forward')} title={t('Forward (Alt+Right)')} disabled={!canGoForward}
        onClick={goForward}><Symbol path="M0 5h9M5 1l4 4-4 4" /></button>
      {overview && <GoTo />}
      <span className="space" data-tauri-drag-region />
      <TextSize />
      <LanguageMenu />
      {!isMac && <>
        <button className="icon" aria-label={t('Minimize')} onClick={() => void appWindow.minimize()}><Symbol path="M0 5h10" /></button>
        <button className="icon" aria-label={t('Maximize')} onClick={() => void appWindow.toggleMaximize()}><Symbol path="M.5.5h9v9h-9z" /></button>
        <button className="icon close" aria-label={t('Close')} onClick={() => void appWindow.close()}><Symbol path="M0 0l10 10M10 0 0 10" /></button>
      </>}
    </div>
  );
}

function Symbol({ path }: { path: string }) {
  return <svg viewBox="0 0 10 10" width="10" height="10" aria-hidden="true"><path d={path} /></svg>;
}

function GoTo() {
  const { goToText } = useWorkspace();
  const [text, setText] = useState('');
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!isShortcut(event, 'g')) return;
      event.preventDefault();
      input.current?.select();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <form onSubmit={(event) => {
      event.preventDefault();
      if (text.trim()) void goToText(text);
      input.current?.blur();
    }}>
      <input ref={input} value={text} spellCheck={false} aria-label={t('Go to an address or name')}
        placeholder={t('Go to an address or name (Ctrl+G)')} onChange={(event) => setText(event.target.value)} />
    </form>
  );
}
