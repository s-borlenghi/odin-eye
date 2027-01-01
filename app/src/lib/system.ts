/** Which system the app runs on. The inspected files are Windows programs everywhere. */
export type System = 'windows' | 'mac' | 'linux';

/** Ctrl and a letter, also with Caps Lock. On a Mac it can be Cmd too. */
export function isShortcut(event: Pick<KeyboardEvent, 'ctrlKey' | 'metaKey' | 'altKey' | 'key'>, letter: string): boolean {
  return (event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === letter;
}

/** Puts a text into the clipboard. */
export async function copyText(text: string): Promise<void> {
  // Not every web view has the clipboard. The old way selects the text and copies that.
  if (navigator.clipboard) return navigator.clipboard.writeText(text);
  const box = document.createElement('textarea');
  box.value = text;
  document.body.append(box);
  box.select();
  const done = document.execCommand('copy');
  box.remove();
  if (!done) throw new Error('The text could not be copied.');
}

export function systemOf(userAgent: string): System {
  if (userAgent.includes('Windows')) return 'windows';
  return userAgent.includes('Macintosh') ? 'mac' : 'linux';
}
