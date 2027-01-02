/** Reads a long list piece by piece, only where the user looks. */
import { useCallback, useRef, useState } from 'react';
import { Pieces } from '../lib/pieces.ts';

const CHUNK = 128;
/** More pieces than this are forgotten, so that scrolling through everything stays small. */
const MOST_CHUNKS = 64;

export type Chunks<T> = { get(place: number): T | undefined; want(first: number, end: number): void };

/** `read` must stay the same function for as long as the list is the same. */
export function useChunks<T>(
  count: number,
  read: (first: number, count: number) => Promise<T[]>,
  onProblem: (reason: unknown) => void,
): Chunks<T> {
  const chunks = useRef(new Pieces<T>(MOST_CHUNKS));
  const [, redraw] = useState(0);

  // At once and not in an effect: the list below asks for its rows before effects of this part run.
  const lastRead = useRef(read);
  if (lastRead.current !== read) {
    lastRead.current = read;
    chunks.current = new Pieces(MOST_CHUNKS);
  }

  const want = useCallback((first: number, end: number) => {
    const mine = chunks.current;
    for (let chunk = Math.floor(first / CHUNK); chunk * CHUNK < Math.min(end, count); chunk++) {
      if (!mine.need(chunk)) continue;
      const start = chunk * CHUNK;
      read(start, Math.min(CHUNK, count - start)).then((rows) => {
        mine.store(chunk, rows);
        // The list may be another one by now.
        if (chunks.current === mine) redraw((old) => old + 1);
      }, (reason: unknown) => {
        mine.forget(chunk);
        onProblem(reason);
      });
    }
  }, [count, read, onProblem]);

  const get = (place: number) => chunks.current.get(Math.floor(place / CHUNK))?.[place % CHUNK];
  return { get, want };
}
