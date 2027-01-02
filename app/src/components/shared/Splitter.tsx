import { useRef, useState } from 'react';
import { t } from '../../languages/index.ts';
import { type Panel, PANELS, readWidth, storeWidth } from '../../lib/panels.ts';

/** How far one press of an arrow key moves it. */
const STEP = 20;

/** The gap beside a panel. Pulling it makes the panel wider or narrower. */
export function Splitter({ panel, side }: { panel: Panel; /** Where the panel is. */ side: 'left' | 'right' }) {
  const [width, setWidth] = useState(() => readWidth(panel));
  const pulled = useRef<{ x: number; width: number }>(undefined);
  const change = (next?: number) => setWidth(storeWidth(panel, next));
  const wider = side === 'left' ? 1 : -1;
  return (
    <div className="splitter" role="separator" tabIndex={0} aria-orientation="vertical" aria-label={t('Width of the panel')}
      aria-valuenow={width} aria-valuemin={PANELS[panel].least}
      title={t('Pull to change the width. A double click brings the usual width back.')}
      // The code keeps the keyboard.
      onMouseDown={(event) => event.preventDefault()}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        pulled.current = { x: event.clientX, width: readWidth(panel) };
      }}
      onPointerMove={(event) => {
        const from = pulled.current;
        if (from && event.clientX !== from.x) change(from.width + (event.clientX - from.x) * wider);
      }}
      onLostPointerCapture={() => { pulled.current = undefined; }}
      onDoubleClick={() => change()}
      onKeyDown={(event) => {
        const by = event.key === 'ArrowRight' ? STEP : event.key === 'ArrowLeft' ? -STEP : 0;
        if (!by || event.altKey) return;
        event.preventDefault();
        change(readWidth(panel) + by * wider);
      }} />
  );
}
