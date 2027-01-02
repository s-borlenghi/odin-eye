import { useCallback } from 'react';
import { api } from '../api.ts';
import { LongList } from '../components/shared/LongList.tsx';
import { t } from '../languages/index.ts';
import { hex } from '../lib/format.ts';
import { useChunks } from '../state/useChunks.ts';
import { offer } from '../lib/menu.ts';
import { useProgram } from '../state/workspace.ts';

const ROW = 16;

/** The bytes of the file. */
export function BytesPage() {
  const { overview, view, full, copy, report } = useProgram();
  const rows = Math.ceil(overview.size / ROW);
  const read = useCallback((first: number, count: number) => (
    api.readBytes(first * ROW, count * ROW)
  ), []);
  const { get, want } = useChunks(rows, read, report);
  const target = view.position === undefined ? undefined : Math.floor(view.position / ROW);
  return (
    <div className="card fill">
      <header><h2>{t('Bytes')}</h2><p className="muted">{t('Position in the file, address in memory, bytes and letters.')}</p></header>
      <LongList label="Bytes" count={rows} rowHeight={22} target={target} again={view} name="bytes" onSeen={want} row={(place) => {
        const row = get(place);
        return (
          <div key={place} className={place === target ? 'line selected' : 'line'} role="listitem"
            onContextMenu={(event) => row && offer(event, [[
              { title: t('Copy the bytes'), run: () => void copy(row.bytes) },
              { title: t('Copy the letters'), run: () => void copy(row.text) },
              row.address !== null && { title: t('Copy the address'), run: () => void copy(full(row.address!)) },
            ]])}>
            <span className="position">{hex(place * ROW, 8)}</span>
            {row && <>
              <span className="address">{row.address === null ? '–' : full(row.address)}</span>
              <span className="byte-row">
                {row.bytes.split(' ').map((byte, column) => (
                  <span key={column} className={place * ROW + column === view.position ? 'here' : byte === '00' ? 'zero' : ''}>{byte}</span>
                ))}
              </span>
              <span className="letters">{row.text}</span>
            </>}
          </div>
        );
      }} />
    </div>
  );
}
