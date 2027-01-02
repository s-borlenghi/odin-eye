/** What a page remembers while another one is shown: filters, chosen rows and where the user was. */
import { useCallback, useState } from 'react';

const kept = new Map<string, unknown>();

/** Another file was opened: nothing of the old one may stay. */
export const forgetKept = () => kept.clear();
export const readKept = <T,>(key: string) => kept.get(key) as T | undefined;
export const keep = (key: string, value: unknown) => { kept.set(key, value); };

/** Like `useState`, but the value is still there when the page comes back. */
export function useKept<T>(key: string, first: T): [T, (value: T) => void] {
  const [value, setValue] = useState<T>(() => (kept.has(key) ? kept.get(key) as T : first));
  const change = useCallback((next: T) => {
    keep(key, next);
    setValue(next);
  }, [key]);
  return [value, change];
}
