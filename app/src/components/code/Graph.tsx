import { useEffect, useMemo, useRef, useState } from 'react';
import type { CodeLine, FunctionView } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { layOut, toPath } from '../../lib/code/graph.ts';
import { keepText, lineClass, type Range } from '../../lib/code/range.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { CodeText } from './CodeText.tsx';

const LINE_HEIGHT = 20;
const LETTER_WIDTH = 7.2;
const PADDING = 12;
const WIDEST = 560;
const MOST_BLOCKS = 800;
const MOST_LINES = 6000;
const ZOOM_STEP = 1.15;

type Props = { code: FunctionView; selected: number; range: Range; onSelect(line: number, more: boolean): void; onFollow(address: number): void };

function width(line: CodeLine): number {
  const letters = line.parts.reduce((sum, [, text]) => sum + text.length, 0)
    + (line.note ? line.note.length + 2 : 0) + (line.comment ? line.comment.length + 4 : 0);
  return Math.min(WIDEST, letters * LETTER_WIDTH + 2 * PADDING + 8);
}

/** The code as blocks with the ways between them. Drag to move, Ctrl and the wheel to zoom. */
export function Graph(props: Props) {
  const { blocks, lines } = props.code;
  if (blocks.length > MOST_BLOCKS || lines.length > MOST_LINES) {
    return <p className="muted empty">{t('This function is too big for a picture. Use the list.')}</p>;
  }
  return <Picture {...props} />;
}

function Picture({ code, selected, range, onSelect, onFollow }: Props) {
  const { full, view } = useWorkspace();
  const area = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(1);
  const layout = useMemo(() => layOut(code.blocks.map(({ first, end, ways }) => ({
    width: Math.max(150, ...code.lines.slice(first, end).map(width)),
    height: (end - first + 1) * LINE_HEIGHT + PADDING,
    ways,
  }))), [code]);

  // Starts with the first block in the middle.
  useEffect(() => {
    const element = area.current!;
    const first = layout.boxes[0];
    element.scrollTo(first ? first.x + 100 - element.clientWidth / 2 : 0, 0);
  }, [layout]);

  // With the keys, the chosen line can leave the picture. Going to the same place again shows it once more.
  useEffect(() => {
    const line = area.current!.querySelector('.line.selected');
    if (!line) return;
    const [box, seen] = [line.getBoundingClientRect(), area.current!.getBoundingClientRect()];
    const isSeen = box.top >= seen.top && box.bottom <= seen.bottom && box.right > seen.left && box.left < seen.right;
    if (!isSeen) line.scrollIntoView({ block: 'center', inline: 'center' });
  }, [selected, layout, view]);

  useEffect(() => {
    const element = area.current!;
    const onWheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const step = event.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP;
      setZoom((old) => Math.min(2, Math.max(0.2, old * step)));
    };
    element.addEventListener('wheel', onWheel, { passive: false });
    return () => element.removeEventListener('wheel', onWheel);
  }, []);

  const drag = (event: React.PointerEvent) => {
    if (event.buttons !== 1) return;
    area.current!.scrollBy(-event.movementX, -event.movementY);
  };

  return (
    <div className="graph" ref={area} onPointerMove={drag}>
      <div style={{ width: layout.width * zoom, height: layout.height * zoom }}>
        <div className="canvas" style={{ width: layout.width, height: layout.height, transform: `scale(${zoom})` }}>
          <svg width={layout.width} height={layout.height} aria-hidden="true">
            <defs>
              {['next', 'yes', 'no', 'jump'].map((kind) => (
                <marker key={kind} id={`arrow-${kind}`} className={kind} viewBox="0 0 8 8" refX="7" refY="4"
                  markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0L8 4L0 8z" /></marker>
              ))}
            </defs>
            {layout.lines.map((line, place) => (
              <path key={place} className={`way ${line.kind}${line.isBack ? ' back' : ''}`}
                d={toPath(line.points)} markerEnd={`url(#arrow-${line.kind})`} />
            ))}
          </svg>
          {code.blocks.map(({ first, end }, place) => (
            <div key={first} className="block" style={{
              left: layout.boxes[place]!.x, top: layout.boxes[place]!.y,
              width: Math.max(150, ...code.lines.slice(first, end).map(width)),
            }}>
              <header>{full(code.lines[first]!.address)}</header>
              {code.lines.slice(first, end).map((line, i) => (
                <div key={line.address} className={lineClass(first + i, selected, range)} data-place={first + i}
                  onMouseDown={keepText} onClick={(event) => onSelect(first + i, event.shiftKey)}
                  onDoubleClick={() => line.target !== null && onFollow(line.target)}>
                  <CodeText line={line} onFollow={onFollow} />
                </div>
              ))}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
