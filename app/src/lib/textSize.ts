/** How large everything in the window is shown. The web view does it, so all sizes stay in proportion. */
import { getCurrentWebview } from '@tauri-apps/api/webview';

const KEY = 'text-size';
/** In percent. */
export const SIZES = [80, 90, 100, 110, 125, 150, 175, 200];
const NORMAL = 100;

export const isSize = (size: number) => SIZES.includes(size);

/** The next size: larger, smaller, or back to the normal one. At the end it stays. */
export function nextSize(now: number, by: 1 | -1 | 0): number {
  if (by === 0) return NORMAL;
  const place = SIZES.indexOf(now) + by;
  return SIZES[Math.max(0, Math.min(place, SIZES.length - 1))]!;
}

/** What Ctrl with this key asks for. On some keyboards + needs Shift, and then it can be =. */
export function sizeKey(event: Pick<KeyboardEvent, 'ctrlKey' | 'metaKey' | 'altKey' | 'key'>): 1 | -1 | 0 | undefined {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return undefined;
  return ({ '+': 1, '=': 1, '-': -1, _: -1, 0: 0 } as const)[event.key as '+'];
}

export function readSize(): number {
  const size = Number(localStorage.getItem(KEY));
  return isSize(size) ? size : NORMAL;
}

export async function showSize(size: number): Promise<void> {
  await getCurrentWebview().setZoom(size / 100);
  localStorage.setItem(KEY, String(size));
}
