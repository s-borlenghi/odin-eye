import { useEffect, useMemo, useRef, useState } from 'react';
import { api, type Comparison, type Difference, type DifferenceKind, type DifferentLine } from '../api.ts';
import { Card } from '../components/shared/Card.tsx';
import { Splitter } from '../components/shared/Splitter.tsx';
import { LongList } from '../components/shared/LongList.tsx';
import { useKept } from '../state/kept.ts';
import { t } from '../languages/index.ts';
import { foldSame, nextChange } from '../lib/code/difference.ts';
import { count, fullAddress } from '../lib/format.ts';
import { colourWords } from '../lib/code/rust.ts';
import { useProgram } from '../state/workspace.ts';

const KINDS: { kind: DifferenceKind; title: string }[] = [
  { kind: 'changed', title: 'Changed' },
  { kind: 'added', title: 'New' },
  { kind: 'removed', title: 'Gone' },
  { kind: 'imports', title: 'Imports' },
  { kind: 'exports', title: 'Exports' },
  { kind: 'texts', title: 'Texts' },
];
const WAIT = 150;

/** What is different between an older version and the open file. */
export function ComparePage() {
  const { overview, chooseOlder, report, addNotes, version } = useProgram();
  const [comparison, setComparison] = useState<Comparison | null>();
  const [isBusy, setIsBusy] = useState(false);
  const [kind, setKind] = useKept<DifferenceKind>('compare kind', 'changed');
  const [chosen, setChosen] = useKept<Difference | undefined>('compare chosen', undefined);

  useEffect(() => { api.readComparison().then(setComparison, report); }, [report, version]);

  const choose = async () => {
    const path = await chooseOlder();
    if (!path) return;
    setIsBusy(true);
    try {
      setComparison(await api.openOlder(path));
      setChosen(undefined);
      setKind('changed');
      report('');
    } catch (reason) { report(reason); } finally { setIsBusy(false); }
  };

  if (comparison === undefined) return null;
  const button = <button className={comparison ? '' : 'main'} disabled={isBusy} onClick={() => void choose()}>
    {isBusy ? t('Comparing…') : t(comparison ? 'Open another older version' : 'Open an older version')}
  </button>;
  if (!comparison) {
    return (
      <div className="scroll">
        <Card title={t('Compare two versions')} action={button}>
          <p>{t('Opens an older version of {name} beside it and shows which functions changed, which are new and which are gone.', { name: overview.name })}</p>
          <p className="muted">{t('This tells you what an update really does, for example which mistake it corrects. Your names and comments in the older version can move to the new one. Both files are only read.')}</p>
        </Card>
      </div>
    );
  }
  return (
    <div className="compare">
      <div className="card">
        <header>
          <h2 title={comparison.name}>{comparison.name} → {overview.name}</h2>
          <div className="buttons">
            {comparison.notes > 0 && <button className="main" title={t('Brings them to the same places in the open file. Yours stay as they are.')}
              onClick={() => void addNotes(api.takeNotes())}>{t('Take over {count} names and comments', { count: count(comparison.notes) })}</button>}
            {button}
          </div>
        </header>
        <div className="switcher" role="group">
          {KINDS.map(({ kind: mine, title }) => (
            <button key={mine} aria-pressed={mine === kind} onClick={() => setKind(mine)}>{t(title)} <small>{count(comparison[mine])}</small></button>
          ))}
        </div>
        <p className="muted">{comparison.isSame ? t('This is the same file.') : t('{count} functions are the same in both.', { count: count(comparison.same) })}</p>
      </div>
      <div className="both">
        <Differences key={`${comparison.name} ${kind}`} kind={kind} chosen={chosen} onChoose={setChosen} imageBase={comparison.imageBase} version={version} />
        {(kind === 'changed' || kind === 'added' || kind === 'removed') && <Splitter panel="functions" side="left" />}
        {(kind === 'changed' || kind === 'added' || kind === 'removed') && <Lines difference={chosen} imageBase={comparison.imageBase} />}
      </div>
    </div>
  );
}

type ListProps = { kind: DifferenceKind; chosen?: Difference; imageBase: string; version: number; onChoose(row: Difference): void };

function Differences({ kind, chosen, imageBase, version, onChoose }: ListProps) {
  const { overview, full, report } = useProgram();
  const [text, setText] = useKept(`compare filter ${kind}`, '');
  const [query, setQuery] = useState(text);
  const [found, setFound] = useState<{ rows: Difference[]; total: number }>();
  useEffect(() => {
    const timer = setTimeout(() => setQuery(text), WAIT);
    return () => clearTimeout(timer);
  }, [text]);
  useEffect(() => {
    let isOld = false;
    api.findDifferences(kind, query).then((next) => { if (!isOld) setFound(next); }, report);
    return () => { isOld = true; };
  }, [kind, query, version, report]);
  const rows = found?.rows ?? [];
  const isCode = kind === 'changed' || kind === 'added' || kind === 'removed';
  const place = (row: Difference) => (row.new !== null ? full(row.new) : fullAddress(row.old ?? 0, imageBase, overview.addressSize));
  return (
    <div className={`row-list differences ${isCode ? 'functions' : 'card only'}`}>
      <div className="filter">
        <input value={text} spellCheck={false} placeholder={t('Filter')} aria-label={t('Filter')} onChange={(event) => setText(event.target.value)} />
        <small>{found ? count(found.total) : '…'}</small>
      </div>
      {found && found.total > rows.length && <p className="muted">{t('The first {count}. Use the filter to find the others.', { count: count(rows.length) })}</p>}
      {found && rows.length === 0 ? <p className="muted empty">{query ? t('Nothing contains this.') : t('There is no difference here.')}</p>
        : <LongList label={kind} name={`compare ${kind}`} count={rows.length} rowHeight={28} resetKey={query} row={(number) => {
          const row = rows[number]!;
          const isChosen = !!chosen && row.old === chosen.old && row.new === chosen.new;
          return isCode ? (
            <button key={number} className="row" role="listitem" aria-current={isChosen || undefined} title={place(row)} onClick={() => onChoose(row)}>
              <span>{row.name}</span><span title={t('How much of the code is the same')}>{row.likeness === null ? '' : `${row.likeness} %`}</span>
            </button>
          ) : (
            <div key={number} className={`row ${row.isNew ? 'added' : 'removed'}`} role="listitem"><span>{row.isNew ? '+' : '−'} {row.name}</span></div>
          );
        }} />}
    </div>
  );
}

function Lines({ difference, imageBase }: { difference?: Difference; imageBase: string }) {
  const { overview, full, show, report, version } = useProgram();
  const [lines, setLines] = useState<DifferentLine[]>();
  const [isAll, setIsAll] = useState(false);
  const [target, setTarget] = useState<number>();
  const asked = useRef(0);
  useEffect(() => {
    setTarget(undefined);
    setLines(undefined);
  }, [difference]);
  useEffect(() => {
    if (!difference) return undefined;
    let isOld = false;
    api.readDifference(difference).then((next) => { if (!isOld) setLines(next); }, report);
    return () => { isOld = true; };
  }, [difference, version, report]);
  const rows = useMemo(() => foldSame(lines ?? [], isAll), [lines, isAll]);
  if (!difference) return <div className="code-area"><p className="muted empty">{t('Choose a function to see what is different.')}</p></div>;

  const { old, new: now, likeness, name } = difference;
  const older = old === null ? '' : fullAddress(old, imageBase, overview.addressSize);
  const isPair = old !== null && now !== null;
  const isHidden = isPair && !!lines && lines.every(({ change }) => change === 'same');
  const jump = (step: 1 | -1) => {
    asked.current += 1;
    setTarget(nextChange(rows, target ?? -1, step));
  };
  return (
    <div className="code-area">
      <div className="code-head">
        <h2 title={name}>{name}</h2>
        <div className="buttons">
          {isPair && !isHidden && <>
            <button onClick={() => jump(-1)} title={t('The change before')} aria-label={t('The change before')}>▴</button>
            <button onClick={() => jump(1)} title={t('The next change')} aria-label={t('The next change')}>▾</button>
            <button aria-pressed={isAll} onClick={() => { setIsAll(!isAll); setTarget(undefined); }}>{t(isAll ? 'Only changes' : 'All lines')}</button>
          </>}
          {now !== null && <button onClick={() => show({ page: 'code', address: now })}>{t('Open in Code')}</button>}
        </div>
      </div>
      <p className="rule-hint muted">
        {isPair ? t('{old} in the older version, {new} in the open file. {likeness} % of the code is the same.', { old: older, new: full(now), likeness: likeness ?? 100 })
          : now !== null ? t('Only the open file has this function, at {address}.', { address: full(now) })
            : t('Only the older version has this function, at {address}.', { address: older })}
      </p>
      {isHidden && <p className="notice">{t('As Rust both are the same. The machine code uses other registers, another order or other data.')}</p>}
      {lines && <LongList label="Difference" count={rows.length} rowHeight={22} target={target} again={asked.current} resetKey={difference} row={(number) => {
        const row = rows[number]!;
        if (row.kind === 'fold') {
          return <button key={number} className="line fold" role="listitem" onClick={() => { setIsAll(true); setTarget(undefined); }}>{t('{count} lines are the same', { count: count(row.count) })}</button>;
        }
        const { change, depth, text } = row.line;
        return (
          <div key={number} className={`line ${change}${number === target ? ' selected' : ''}`} role="listitem">
            <span className="sign">{change === 'added' ? '+' : change === 'removed' ? '−' : ''}</span>
            <span style={{ paddingLeft: depth * 24 }}>{colourWords(text).map(([kind, part], place) => <span key={place} className={kind}>{part}</span>)}</span>
          </div>
        );
      }} />}
    </div>
  );
}
