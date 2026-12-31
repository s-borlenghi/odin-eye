/** Which system the app runs on. The inspected files are Windows programs everywhere. */
export type System = 'windows' | 'mac' | 'linux';

export function systemOf(userAgent: string): System {
  if (userAgent.includes('Windows')) return 'windows';
  return userAgent.includes('Macintosh') ? 'mac' : 'linux';
}
