/** The window is drawn by a browser. Its own menu and keys do not belong in an app. */
import type { System } from './system.ts';

/** Help, find again and reload. F7 would ask whether the text should get a cursor. */
const KEYS = ['F1', 'F3', 'F5', 'F7'];
/** Find, next place, downloads, print, reload, save the page, show its source. */
const LETTERS = ['f', 'g', 'j', 'p', 'r', 's', 'u'];

type Key = Pick<KeyboardEvent, 'ctrlKey' | 'metaKey' | 'altKey' | 'key'>;

/** Whether the browser would do something of its own. Ctrl and a letter move the cursor on a Mac. */
export function isBrowserKey({ ctrlKey, metaKey, altKey, key }: Key, system: System): boolean {
  const isCommand = system === 'mac' ? metaKey : ctrlKey;
  // Ctrl and Alt together are AltGr, which writes a letter.
  return KEYS.includes(key) || (isCommand && !altKey && LETTERS.includes(key.toLowerCase()));
}

/** Fields keep the menu of the system: only it may paste. */
export const isTextField = (target: EventTarget | null) => (
  target instanceof Element && !!target.closest('textarea, input:not([type=checkbox])')
);
