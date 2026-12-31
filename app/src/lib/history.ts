/** Where the user is and was, for the back and forward buttons. */

export type History<T> = { readonly past: readonly T[]; readonly now: T; readonly next: readonly T[] };

const LONGEST = 200;

export function start<T>(now: T): History<T> {
  return { past: [], now, next: [] };
}

export function visit<T>(history: History<T>, now: T): History<T> {
  return { past: [...history.past, history.now].slice(-LONGEST), now, next: [] };
}

export function back<T>(history: History<T>): History<T> {
  const now = history.past.at(-1);
  if (now === undefined) return history;
  return { past: history.past.slice(0, -1), now, next: [history.now, ...history.next] };
}

export function forward<T>(history: History<T>): History<T> {
  const [now, ...next] = history.next;
  if (now === undefined) return history;
  return { past: [...history.past, history.now], now, next };
}
