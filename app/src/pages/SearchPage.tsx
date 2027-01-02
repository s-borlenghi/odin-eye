import { type FormEvent, useState } from 'react';
import { api, type Hit, type SearchKind } from '../api.ts';
import { LongList } from '../components/shared/LongList.tsx';
import { t } from '../languages/index.ts';
import { count, hex } from '../lib/format.ts';
import { offer } from '../lib/menu.ts';
import { useProgram } from '../state/workspace.ts';

const KINDS: Record<SearchKind, { title: string; example: string }> = {
  bytes: { title: 'Bytes', example: '48 8B ?? 0?' },
  text: { title: 'Text', example: 'http' },
  wide: { title: 'Text, 2 bytes per letter', example: 'Software\\Microsoft' },
  int8: { title: 'Number, 1 byte', example: '255' },
  int16: { title: 'Number, 2 bytes', example: '0x1f90' },
  int32: { title: 'Number, 4 bytes', example: '1000' },
  int64: { title: 'Number, 8 bytes', example: '-1' },
  float: { title: 'Decimal, 4 bytes', example: '0.5' },
  double: { title: 'Decimal, 8 bytes', example: '3.14' },
};

// Kept while other pages are shown.
let last: { sha256: string; kind: SearchKind; query: string; found?: { rows: Hit[]; isCut: boolean } } | undefined;

export function SearchPage() {
  const { overview, full, show, copy, report } = useProgram();
  const old = last?.sha256 === overview.sha256 ? last : undefined;
  const [kind, setKind] = useState<SearchKind>(old?.kind ?? 'bytes');
  const [query, setQuery] = useState(old?.query ?? '');
  const [found, setFound] = useState(old?.found);

  const search = async (event: FormEvent) => {
    event.preventDefault();
    try {
      const next = await api.search(kind, query);
      setFound(next);
      last = { sha256: overview.sha256, kind, query, found: next };
      report('');
    } catch (reason) { report(reason); }
  };
  const open = ({ address, position, isCode }: Hit) => (
    show(isCode && address !== null ? { page: 'code', address } : { page: 'bytes', position })
  );

  return (
    <div className="card fill">
      <header><h2>{t('Search')}</h2><p className="muted">{t('Looks through the whole file. ? stands for an unknown half of a byte.')}</p></header>
      <form className="search" onSubmit={(event) => void search(event)}>
        <select value={kind} aria-label={t('What to search for')} onChange={(event) => setKind(event.target.value as SearchKind)}>
          {Object.entries(KINDS).map(([name, { title }]) => <option key={name} value={name}>{t(title)}</option>)}
        </select>
        <input autoFocus value={query} spellCheck={false} aria-label={t('Search')} placeholder={t('For example {example}', { example: KINDS[kind].example })}
          onChange={(event) => setQuery(event.target.value)} />
        <button className="main" disabled={!query}>{t('Search')}</button>
      </form>
      {found && <p className="muted">
        {found.isCut ? t('The first {count} places. Search for something longer to see fewer.', { count: count(found.rows.length) }) : t('{count} places', { count: count(found.rows.length) })}
      </p>}
      {found && found.rows.length > 0 && (
        <div className="row-list hits">
          <div className="row head"><span>{t('In the file')}</span><span>{t('Address')}</span><span>{t('Where')}</span><span>{t('Bytes')}</span></div>
          <LongList label="Places" name="hits" count={found.rows.length} rowHeight={28} resetKey={found} row={(place) => {
            const hit = found.rows[place]!;
            return (
              <button key={place} className="row" role="listitem" onClick={() => open(hit)}
                onContextMenu={(event) => offer(event, [
                  [
                    { title: t('Open'), run: () => open(hit) },
                    { title: t('Show in Bytes'), run: () => show({ page: 'bytes', position: hit.position }) },
                  ],
                  [
                    hit.address !== null && { title: t('Copy the address'), run: () => void copy(full(hit.address!)) },
                    { title: t('Copy the bytes'), run: () => void copy(hit.bytes) },
                  ],
                ])}>
                <span className="mono">{hex(hit.position, 8)}</span>
                <span className="mono">{hit.address === null ? '–' : full(hit.address)}</span>
                <span>{hit.name}</span><span className="mono">{hit.bytes}</span>
              </button>
            );
          }} />
        </div>
      )}
    </div>
  );
}
