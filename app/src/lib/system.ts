/** Which system the app runs on. The inspected files are Windows programs everywhere. */
export type System = 'windows' | 'mac' | 'linux';

/** Ctrl and a letter, also with Caps Lock. On a Mac it can be Cmd too. */
export function isShortcut(event: Pick<KeyboardEvent, 'ctrlKey' | 'metaKey' | 'altKey' | 'key'>, letter: string): boolean {
  return (event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === letter;
}

export function systemOf(userAgent: string): System {
  if (userAgent.includes('Windows')) return 'windows';
  return userAgent.includes('Macintosh') ? 'mac' : 'linux';
}
