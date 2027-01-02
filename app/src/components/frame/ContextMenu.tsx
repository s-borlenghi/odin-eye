import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../../languages/index.ts';
import { isTextField } from '../../lib/browser.ts';
import { keepInside, type MenuItem, nextItem, offered } from '../../lib/menu.ts';
import { useWorkspace } from '../../state/workspace.ts';

type Open = { x: number; y: number; groups: MenuItem[][]; /** What had the keyboard before. */ before: Element | null };

/** Takes the place of the menu that the browser shows on a right click: what the pressed place
 * offers, and before that a copy of marked text. */
export function ContextMenu() {
  const { copy } = useWorkspace();
  const [open, setOpen] = useState<Open>();
  const menu = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onMenu = (event: MouseEvent) => {
      if (isTextField(event.target)) return;
      event.preventDefault();
      // Nothing behind an open dialog can be pressed.
      if (document.querySelector('dialog[open]')) return;
      const marked = getSelection();
      const isOnText = !!marked && !marked.isCollapsed && marked.containsNode(event.target as Node, true);
      const text = isOnText ? marked.toString() : '';
      const { groups, at } = offered(event);
      const all = text ? [[{ title: t('Copy the marked text'), run: () => copy(text) }], ...groups] : groups;
      if (all.length === 0) { setOpen(undefined); return; }
      const box = at?.getBoundingClientRect();
      // The menu itself can be pressed too. What had the keyboard before it stays the same.
      setOpen((old) => ({
        x: box ? box.left + 90 : event.clientX, y: box?.bottom ?? event.clientY, groups: all,
        before: old?.before ?? document.activeElement,
      }));
    };
    window.addEventListener('contextmenu', onMenu);
    return () => window.removeEventListener('contextmenu', onMenu);
  }, [copy]);

  useLayoutEffect(() => {
    const box = menu.current;
    if (!open || !box) return;
    box.style.left = `${keepInside(open.x, box.offsetWidth, innerWidth)}px`;
    box.style.top = `${keepInside(open.y, box.offsetHeight, innerHeight)}px`;
    box.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return undefined;
    const close = () => setOpen(undefined);
    const onPress = (event: PointerEvent) => { if (!menu.current?.contains(event.target as Node)) close(); };
    window.addEventListener('pointerdown', onPress);
    window.addEventListener('wheel', close);
    window.addEventListener('resize', close);
    window.addEventListener('blur', close);
    return () => {
      window.removeEventListener('pointerdown', onPress);
      window.removeEventListener('wheel', close);
      window.removeEventListener('resize', close);
      window.removeEventListener('blur', close);
    };
  }, [open]);

  if (!open) return null;
  const close = () => {
    setOpen(undefined);
    if (open.before instanceof HTMLElement) open.before.focus({ preventScroll: true });
  };
  const onKey = (event: KeyboardEvent) => {
    // The page behind must not hear the keys.
    event.stopPropagation();
    if (event.key === 'Enter' || event.key === ' ') return;
    event.preventDefault();
    if (event.key === 'Escape' || event.key === 'Tab') { close(); return; }
    const items = [...menu.current!.querySelectorAll('button')];
    const next = nextItem(event.key, items.indexOf(document.activeElement as HTMLButtonElement), items.length);
    if (next !== undefined) items[next]!.focus();
  };
  return (
    <div className="menu context-menu" role="menu" ref={menu} tabIndex={-1} onKeyDown={onKey}>
      {open.groups.map((group, number) => (
        <div key={number} role="group">
          {group.map(({ title, keys, run }) => (
            <button key={title} role="menuitem" tabIndex={-1} onPointerMove={({ currentTarget }) => currentTarget.focus()}
              onClick={() => { close(); run(); }}><span>{title}</span>{keys && <small>{t(keys)}</small>}</button>
          ))}
        </div>
      ))}
    </div>
  );
}
