import { type FormEvent, type MouseEvent as PageMouseEvent, useCallback, useEffect, useRef, useState } from 'react';
import { api, type MemoryMatch, type MemoryQuestion, type MemorySort, type MemoryView } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { offer } from '../../lib/menu.ts';
import { useKept } from '../../state/kept.ts';
import { useProgram } from '../../state/workspace.ts';
import { AskDialog } from '../shared/AskDialog.tsx';

const SORTS: Record<MemorySort, { title: string }> = {
  u32: { title: 'Number, 4 bytes' }, u64: { title: 'Number, 8 bytes' }, u16: { title: 'Number, 2 bytes' }, u8: { title: 'Number, 1 byte' },
  f32: { title: 'Decimal number, 4 bytes' }, f64: { title: 'Decimal number, 8 bytes' },
  text: { title: 'Text (UTF-8)' }, wide: { title: 'Text (UTF-16)' },
};
const QUESTIONS: Record<MemoryQuestion, { title: string }> = {
  is: { title: 'is now' }, any: { title: 'is not known yet' },
  changed: { title: 'has changed' }, same: { title: 'has not changed' }, grown: { title: 'got bigger' }, shrunk: { title: 'got smaller' },
};
const isText = (sort: MemorySort) => sort === 'text' || sort === 'wide';
/** How often to read the values of a running program again, in milliseconds. */
const PAUSE = 500;

/** `moment` is another one after each step of the program. */
type Props = {
  isRunning: boolean; moment: unknown;
  /** Shows a place in memory. */
  onOpen?(address: string): void;
  /** Stops the program when it uses this place. */
  onWatch(address: string, size: number, isReadToo: boolean): void;
};
/** The button does the same as the right mouse button on its row. Pressed with a key, it has no place of the mouse. */
const openMenu = ({ currentTarget }: PageMouseEvent) => {
  const { left, bottom } = currentTarget.getBoundingClientRect();
  currentTarget.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: left, clientY: bottom }));
};

/** Finds the place of a value in the memory of the program, by searching again after it changed. */
export function MemorySearch({ isRunning, moment, onOpen, onWatch }: Props) {
  const { copy, report } = useProgram();
  const [view, setView] = useState<MemoryView>();
  const [sort, setSort] = useKept<MemorySort>('memory sort', 'u32');
  const [question, setQuestion] = useState<MemoryQuestion>('is');
  const [value, setValue] = useKept('memory value', '');
  const [isSearching, setIsSearching] = useState(false);
  const [changed, setChanged] = useState<MemoryMatch>();
  /** The user wants to begin again. Until then, answers still speak of the old search. */
  const [isFresh, setIsFresh] = useState(false);
  /** Only the newest answer counts. */
  const asked = useRef(0);

  /** Says whether it worked. */
  const use = useCallback(async (work: Promise<MemoryView>, isQuiet = false) => {
    const number = ++asked.current;
    try {
      const next = await work;
      if (number !== asked.current) return false;
      if (!isQuiet) report('');
      setView(next);
      return true;
    } catch (reason) {
      // The program can end between two looks. The page says so by itself.
      if (!isQuiet && number === asked.current) report(reason);
      return false;
    }
  }, [report]);

  useEffect(() => {
    if (isRunning || isSearching) return;
    void use(api.readMatches(), true);
  }, [moment, isRunning, isSearching, use]);
  useEffect(() => {
    if (!isRunning || isSearching) return undefined;
    const timer = setInterval(() => void use(api.readMatches(), true), PAUSE);
    return () => clearInterval(timer);
  }, [isRunning, isSearching, use]);
  useEffect(() => () => { asked.current = -1; }, []);

  const old = isFresh ? null : view?.sort ?? null;
  const used = old ?? sort;
  const questions = (Object.keys(QUESTIONS) as MemoryQuestion[]).filter((name) => (
    name === 'is' || (old === null ? name === 'any' && !isText(sort) : name !== 'any' && (!isText(used) || name === 'changed' || name === 'same'))
  ));
  const asks = questions.includes(question) ? question : 'is';
  const find = async (isNew: boolean) => {
    setIsSearching(true);
    if (await use(api.searchMemory(used, asks, value, isNew))) setIsFresh(false);
    setIsSearching(false);
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!isSearching) void find(old === null);
  };
  const restart = () => {
    setIsFresh(true);
    setQuestion('is');
  };

  const hold = (match: MemoryMatch) => void use(api.holdMemory(match.address, !match.isHeld));
  const onMenu = (event: PageMouseEvent, match: MemoryMatch) => offer(event, [
    match.now !== null && [
      { title: t('Stop when the program writes here'), run: () => onWatch(match.address, match.size, false) },
      { title: t('Stop when it reads or writes here'), run: () => onWatch(match.address, match.size, true) },
    ],
    match.now !== null && [
      { title: t('Change the value'), run: () => setChanged(match) },
      { title: match.isHeld ? t('Do not hold it any more') : t('Hold this value'), run: () => hold(match) },
    ],
    [
      onOpen && { title: t('Show it in the memory'), run: () => onOpen(match.address) },
      { title: t('Copy the address'), run: () => void copy(match.address) },
    ],
  ].map((group) => group || []));
  const row = (match: MemoryMatch) => (
    <li key={match.address} onContextMenu={(event) => onMenu(event, match)}>
      {onOpen
        ? <button className="link" title={`${match.name ?? ''} ${match.address}`.trim()} onClick={() => onOpen(match.address)}>{match.name ?? match.address}</button>
        : <span title={`${match.name ?? ''} ${match.address}`.trim()}>{match.name ?? match.address}</span>}
      {match.now === null
        ? <small>{t('gone')}</small>
        : <button className={`link value ${match.now !== match.old ? 'other' : ''}`} title={`${t('Before:')} ${match.old}`} onClick={() => setChanged(match)}>{match.now || '""'}</button>}
      <input type="checkbox" checked={match.isHeld} aria-label={t('Hold this value')} title={t('Hold this value')}
        onChange={() => hold(match)} />
      <button className="link" aria-label={t('More')} title={t('More')} onClick={openMenu}>⋯</button>
    </li>
  );
  const held = view?.held ?? [];
  const rows = old === null ? [] : view!.rows.filter(({ isHeld }) => !isHeld);
  return (
    <section className="memory-search">
      <h3>{t('Find a value')}</h3>
      <p className="muted">{t('Search for a number that the program shows. Let it change, and search again for the new one, until few places are left.')}</p>
      <form onSubmit={submit}>
        <select value={used} disabled={old !== null} aria-label={t('Kind of value')} onChange={(event) => setSort(event.target.value as MemorySort)}>
          {(Object.keys(SORTS) as MemorySort[]).map((name) => <option key={name} value={name}>{t(SORTS[name].title)}</option>)}
        </select>
        <div className="asks">
          <select value={asks} aria-label={t('What is known about it')} onChange={(event) => setQuestion(event.target.value as MemoryQuestion)}>
            {questions.map((name) => <option key={name} value={name}>{t(QUESTIONS[name].title)}</option>)}
          </select>
          {asks === 'is' && <input aria-label={t('Value')} placeholder={t('Value')} value={value} spellCheck={false} onChange={(event) => setValue(event.target.value)} />}
        </div>
        <div className="buttons">
          <button className="main" disabled={isSearching}>{old === null ? t('Search') : t('Search again')}</button>
          {old !== null && <button type="button" disabled={isSearching} onClick={restart}>{t('New search')}</button>}
        </div>
      </form>
      {old !== null && <p role="status">
        {view!.count === 0 ? t('Nothing was found.') : t('Places: {count}', { count: view!.count.toLocaleString() })}
        {view!.rows.length < view!.count && ` · ${t('the first {count} are shown', { count: view!.rows.length })}`}
      </p>}
      {old !== null && view!.isCut && <p className="warning-text">{t('The program uses so much memory that only a part was searched.')}</p>}
      {(held.length > 0 || rows.length > 0) && <p className="muted">{t('Press a value to change it. The box holds it: if the program changes it, it is set back at once.')}</p>}
      {held.length > 0 && <ul className="places held">{held.map(row)}</ul>}
      {rows.length > 0 && <ul className="places">{rows.map(row)}</ul>}
      {changed && <AskDialog title={t('Change {name}', { name: changed.name ?? changed.address })}
        hint={t('The program uses the new value at once. A wrong one can make it crash.')} value={changed.now ?? ''}
        onClose={() => setChanged(undefined)} onSave={(value) => void use(api.changeMemory(changed.address, value))} />}
    </section>
  );
}
