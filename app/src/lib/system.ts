/** Which system the app runs on. It says nothing about the inspected file. */
export type System = 'windows' | 'mac' | 'linux';

/** Ctrl and a letter, also with Caps Lock. On a Mac it can be Cmd too. */
export function isShortcut(event: Pick<KeyboardEvent, 'ctrlKey' | 'metaKey' | 'altKey' | 'key'>, letter: string): boolean {
  return (event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === letter;
}

/** The one that this computer has. */
export const SYSTEM = systemOf(navigator.userAgent);

/** Puts a text into the clipboard. */
export async function copyText(text: string): Promise<void> {
  // Not every web view has the clipboard, or allows it. The old way selects the text and copies that.
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch { /* the old way */ }
  const before = document.activeElement;
  const box = document.createElement('textarea');
  box.value = text;
  // Nothing outside of an open dialog can be selected.
  (document.querySelector('dialog[open]') ?? document.body).append(box);
  box.select();
  const done = document.execCommand('copy');
  box.remove();
  if (before instanceof HTMLElement) before.focus();
  if (!done) throw new Error('The text could not be copied.');
}

export function systemOf(userAgent: string): System {
  if (userAgent.includes('Windows')) return 'windows';
  return userAgent.includes('Macintosh') ? 'mac' : 'linux';
}
