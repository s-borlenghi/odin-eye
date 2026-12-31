import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useRef, useState } from 'react';
import { useWorkspace } from '../workspace.ts';

/** Moves the window and holds its buttons. The symbols come from the icon font of Windows. */
export function Titlebar() {
  const { overview, canGoBack, canGoForward, goBack, goForward, chooseFile } = useWorkspace();
  const appWindow = getCurrentWindow();
  return (
    <div className="titlebar" data-tauri-drag-region>
      <span className="brand" data-tauri-drag-region>
        <img src="/eye.svg" alt="" />Odin Eye
      </span>
      <button className="icon" aria-label="Back" title="Back (Alt+Left)" disabled={!canGoBack}
        onClick={goBack}>{'\uE72B'}</button>
      <button className="icon" aria-label="Forward" title="Forward (Alt+Right)" disabled={!canGoForward}
        onClick={goForward}>{'\uE72A'}</button>
      {overview && <GoTo />}
      <span className="space" data-tauri-drag-region />
      <button className="open" title="Open a file (Ctrl+O)" onClick={() => void chooseFile()}>Open file</button>
      <button className="icon" aria-label="Minimize" onClick={() => void appWindow.minimize()}>{'\uE921'}</button>
      <button className="icon" aria-label="Maximize" onClick={() => void appWindow.toggleMaximize()}>{'\uE922'}</button>
      <button className="icon close" aria-label="Close" onClick={() => void appWindow.close()}>{'\uE8BB'}</button>
    </div>
  );
}

function GoTo() {
  const { goToText } = useWorkspace();
  const [text, setText] = useState('');
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!event.ctrlKey || event.key !== 'g') return;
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
      <input ref={input} value={text} spellCheck={false} aria-label="Go to an address or name"
        placeholder="Go to an address or name (Ctrl+G)" onChange={(event) => setText(event.target.value)} />
    </form>
  );
}
