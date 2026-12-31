import { useEffect, useState } from 'react';
import { api, type Reference, type Row } from '../api.ts';
import { CutNote } from '../components/Details.tsx';
import { RowList } from '../components/RowList.tsx';
import { t } from '../languages/index.ts';
import { count, kindOfUse } from '../lib/format.ts';
import { useProgram } from '../workspace.ts';

type Props = { list: 'texts' | 'imports' | 'exports' };

const TITLES = {
  texts: { title: 'Texts', detail: 'Kind', hint: 'Readable texts in the file. Choose one to see the code that uses it.' },
  imports: { title: 'Imports', detail: 'Library', hint: 'Functions that the program asks Windows and other libraries for.' },
  exports: { title: 'Exports', detail: 'Number', hint: 'Functions that the file offers to others.' },
};

/** Only this detail is a word of ours. The others are names and numbers from the file. */
const detailOf = (list: Props['list'], row: Row) => (list === 'texts' && row.detail ? t('wide') : row.detail);

/** Texts, imports or exports, and beside them who uses the chosen one. */
export function ListPage({ list }: Props) {
  const { full, goTo } = useProgram();
  const [chosen, setChosen] = useState<Row>();
  const { title, detail, hint } = TITLES[list];
  return (
    <div className="list-page">
      <div className="card fill">
        <header><h2>{t(title)}</h2><p className="muted">{t(hint)}</p></header>
        <RowList list={list} className="wide"
          columns={[
            { title: t('Address'), order: 'place' }, { title: t('Name'), order: 'name' }, { title: t(detail) },
            { title: t('Uses'), order: 'uses' },
          ]}
          cells={(row) => <>
            <span className="mono">{row.address === null ? '–' : full(row.address)}</span>
            <span title={row.name}>{row.name}</span><span title={detailOf(list, row)}>{detailOf(list, row)}</span><span>{row.uses}</span>
          </>}
          isCurrent={(row) => row.address === chosen?.address}
          onOpen={setChosen} />
      </div>
      {chosen && chosen.address !== null && (
        <div className="details">
          <section>
            <h2 title={chosen.name}>{chosen.name}</h2>
            <p className="muted">{full(chosen.address)}{chosen.detail && ` · ${detailOf(list, chosen)}`}</p>
            <div className="buttons">
              <button className="main" onClick={() => void goTo(chosen.address!)}>{t('Go there')}</button>
            </div>
          </section>
          <Uses address={chosen.address} />
        </div>
      )}
    </div>
  );
}

function Uses({ address }: { address: number }) {
  const { goTo, full, report } = useProgram();
  const [found, setFound] = useState<{ total: number; rows: Reference[] }>();
  useEffect(() => {
    let isOld = false;
    api.readReferences(address).then((next) => { if (!isOld) setFound(next); }, report);
    return () => { isOld = true; };
  }, [address, report]);
  return (
    <section>
      <h3>{t('Used by')} <small>{count(found?.total ?? 0)}</small></h3>
      {found?.total === 0 && <p className="muted">{t('No direct use was found. It may be reached in another way, for example through a table.')}</p>}
      <ul>
        {found?.rows.map(({ from, name, kind }) => (
          <li key={`${from} ${kind}`}>
            <button title={full(from)} onClick={() => void goTo(from)}><i>{kindOfUse(kind)}</i>{name}</button>
          </li>
        ))}
      </ul>
      {found && <CutNote found={found} />}
    </section>
  );
}
