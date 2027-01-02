import { useEffect, useRef, useState } from 'react';
import { t } from '../../languages/index.ts';
import { isTextField } from '../../lib/browser.ts';
import { copyText } from '../../lib/system.ts';
import { useWorkspace } from '../../state/workspace.ts';

type Place = { x: number; y: number; text: string };

/** Takes the place of the menu that the browser shows on a right click. Marked text can be copied. */
export function TextMenu() {
  const { report } = useWorkspace();
  const [place, setPlace] = useState<Place>();
  const menu = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onMenu = (event: MouseEvent) => {
      if (isTextField(event.target)) return;
      event.preventDefault();
      const marked = getSelection();
      const isOnText = !!marked && !marked.isCollapsed && marked.containsNode(event.target as Node, true);
      // Nothing behind an open dialog can be pressed.
      const canOpen = isOnText && !document.querySelector('dialog[open]');
      setPlace(canOpen ? { x: event.clientX, y: event.clientY, text: marked.toString() } : undefined);
    };
    window.addEventListener('contextmenu', onMenu);
    return () => window.removeEventListener('contextmenu', onMenu);
  }, []);

  useEffect(() => {
    if (!place) return;
    menu.current?.querySelector('button')?.focus();
    const close = () => setPlace(undefined);
    const onPress = (event: PointerEvent) => { if (!menu.current?.contains(event.target as Node)) close(); };
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape' || event.key === 'Tab') close(); };
    window.addEventListener('pointerdown', onPress);
    window.addEventListener('keydown', onKey);
    window.addEventListener('wheel', close);
    window.addEventListener('resize', close);
    window.addEventListener('blur', close);
    return () => {
      window.removeEventListener('pointerdown', onPress);
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('wheel', close);
      window.removeEventListener('resize', close);
      window.removeEventListener('blur', close);
    };
  }, [place]);

  if (!place) return null;
  const copy = () => {
    setPlace(undefined);
    copyText(place.text).catch(report);
  };
  return (
    <div className="menu text-menu" role="menu" ref={menu}
      style={{ left: `min(${place.x}px, 100vw - 140px)`, top: `min(${place.y}px, 100vh - 60px)` }}>
      <button role="menuitem" onClick={copy}>{t('Copy')}</button>
    </div>
  );
}
