import { useEffect, useState } from 'react';
import { api, type Reference, type Row } from '../api.ts';
import { CopyDialog } from '../components/shared/CopyDialog.tsx';
import { CutNote } from '../components/shared/Details.tsx';
import { RowList } from '../components/shared/RowList.tsx';
import type { MenuGroups } from '../lib/menu.ts';
import { Splitter } from '../components/shared/Splitter.tsx';
import { useKept } from '../state/kept.ts';
import { t } from '../languages/index.ts';
import { rowFacts, SHOWN_USES, type Use } from '../lib/code/ask.ts';
import { count, kindOfUse } from '../lib/format.ts';
import { useProgram } from '../state/workspace.ts';

type Props = { list: 'texts' | 'imports' | 'exports' };

const TITLES = {
  texts: { title: 'Texts', detail: 'Kind', hint: 'Readable texts in the file. Choose one to see the code that uses it.' },
  imports: { title: 'Imports', detail: 'Library', hint: 'Functions that the program asks the system and other libraries for.' },
  exports: { title: 'Exports', detail: 'Number', hint: 'Functions that the file offers to others.' },
};

/** Only this detail is a word of ours. The others are names and numbers from the file. */
const detailOf = (list: Props['list'], row: Row) => (list === 'texts' && row.detail ? t('wide') : row.detail);

/** Texts, imports or exports, and beside them who uses the chosen one. */
export function ListPage({ list }: Props) {
  const { overview, full, goTo, showBytes, copy, report } = useProgram();
  const [chosen, setChosen] = useKept<Row | undefined>(`${list} chosen`, undefined);
  const [facts, setFacts] = useState<string>();
  const { title, detail, hint } = TITLES[list];

  const ask = async (row: Row, address: number) => {
    try {
      const references = await api.readReferences(address);
      const uses: Use[] = await Promise.all(references.rows.slice(0, SHOWN_USES).map(async (reference) => (
        { reference, code: await api.readFunction(reference.from) }
      )));
      setFacts(rowFacts(overview.machine, list, row, references, uses, full));
    } catch (reason) { report(reason); }
  };

  const menu = (row: Row): MenuGroups => {
    const { address, name } = row;
    return [
      address === null ? [] : [
        { title: t('Show who uses it'), run: () => setChosen(row) },
        { title: t('Go there'), run: () => void goTo(address) },
        { title: t('Show in Bytes'), run: () => void showBytes(address) },
      ],
      [
        { title: t('Copy the name'), run: () => void copy(name) },
        address !== null && { title: t('Copy the address'), run: () => void copy(full(address)) },
        address !== null && { title: t('Copy for an AI'), run: () => void ask(row, address) },
      ],
    ];
  };

  return (
    <div className="list-page">
      <div className="card fill">
        <header><h2>{t(title)}</h2><p className="muted">{t(hint)}</p></header>
        <RowList list={list} className="wide" menu={menu}
          short={list === 'texts' ? { title: t('Only texts that code uses'), hint: t('Many short texts are only numbers that look like letters.') } : undefined}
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
      {chosen && chosen.address !== null && <Splitter panel="details" side="right" />}
      {chosen && chosen.address !== null && (
        <div className="details">
          <section>
            <h2 title={chosen.name}>{chosen.name}</h2>
            <p className="muted">{full(chosen.address)}{chosen.detail && ` · ${detailOf(list, chosen)}`}</p>
            <div className="buttons">
              <button className="main" onClick={() => void goTo(chosen.address!)}>{t('Go there')}</button>
              <button onClick={() => void ask(chosen, chosen.address!)}>{t('Copy for an AI')}</button>
            </div>
          </section>
          <Uses address={chosen.address} />
        </div>
      )}
      {facts !== undefined && (
        <CopyDialog parts={[{ title: t(title), facts }]} onClose={() => setFacts(undefined)}
          questions={[{ question: list, title: t('Explain it') }, { question: null, title: t('Only the facts') }]} />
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
