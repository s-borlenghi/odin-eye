import { useCallback, useEffect, useRef, useState } from 'react';
import { t } from '../../languages/index.ts';
import { nextSize, readSize, showSize, SIZES, sizeKey } from '../../lib/textSize.ts';
import { useWorkspace } from '../../state/workspace.ts';

/** Makes everything in the window smaller or larger, for people who need larger letters. */
export function TextSize() {
  const { report } = useWorkspace();
  const [size, setSize] = useState(readSize);
  const now = useRef(size);
  const change = useCallback((by: 1 | -1 | 0) => {
    const next = nextSize(now.current, by);
    now.current = next;
    showSize(next).then(() => setSize(next), report);
  }, [report]);
  useEffect(() => { showSize(now.current).catch(report); }, [report]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const by = sizeKey(event);
      if (by === undefined) return;
      event.preventDefault();
      change(by);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [change]);
  return (
    <div className="text-size" role="group" aria-label={t('Text size: {size} %', { size })}>
      <button className="icon" aria-label={t('Smaller text')} title={`${t('Smaller text')} (Ctrl+-)`} disabled={size === SIZES[0]} onClick={() => change(-1)}>A</button>
      <button className="icon" aria-label={t('Larger text')} title={`${t('Larger text')} (Ctrl++)`} disabled={size === SIZES.at(-1)} onClick={() => change(1)}>A</button>
      <span className="unseen" role="status">{size === 100 ? '' : t('Text size: {size} %', { size })}</span>
    </div>
  );
}
