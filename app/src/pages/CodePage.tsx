import { type KeyboardEvent, type MouseEvent, useCallback, useEffect, useRef, useState } from 'react';
import { api, type CodeLine, type FunctionView, type Named, type RustLine } from '../api.ts';
import { AskDialog } from '../components/shared/AskDialog.tsx';
import { CopyDialog } from '../components/shared/CopyDialog.tsx';
import { Details } from '../components/shared/Details.tsx';
import { Graph } from '../components/code/Graph.tsx';
import { LineHelp } from '../components/code/LineHelp.tsx';
import { Splitter } from '../components/shared/Splitter.tsx';
import { Listing } from '../components/code/Listing.tsx';
import { RowList } from '../components/shared/RowList.tsx';
import { RustCode } from '../components/code/RustCode.tsx';
import { t } from '../languages/index.ts';
import { functionFacts, lineText, partFacts, type Question, rustTexts } from '../lib/code/ask.ts';
import { count, hex } from '../lib/format.ts';
import { lineAt, type Range, rangeOf } from '../lib/code/range.ts';
import { kindOfId, namedIn } from '../lib/code/rust.ts';
import { type MenuGroups, offer, pressedLine } from '../lib/menu.ts';
import { isShortcut } from '../lib/system.ts';
import { canCalculate, canDebug } from '../lib/tools.ts';
import { type CodeStyle, useProgram } from '../state/workspace.ts';

type Editing =
  | { what: 'name' | 'comment'; address: number; value: string }
  | { what: 'variable'; address: number; value: string; id: string };

const NO_VARIABLES: ReadonlyMap<string, string> = new Map();

const STYLES: [CodeStyle, string][] = [['list', 'List'], ['graph', 'Graph'], ['rust', 'Rust']];

const QUESTIONS: { question: Question | null; title: string }[] = [
  { question: 'explain', title: 'Explain it' },
  { question: 'name', title: 'Suggest a name' },
  { question: 'rust', title: 'Write it as Rust' },
  { question: null, title: 'Only the code' },
];

export function CodePage() {
  const { overview, markPlace, view, version, report, show, showBytes, copy, goTo, full, setName, setComment, setVariable, takeOut, codeStyle, setCodeStyle, hasBytes, setHasBytes } = useProgram();
  const [code, setCode] = useState<FunctionView | null>();
  const [selected, setSelected] = useState(0);
  const [rust, setRust] = useState<RustLine[] | null>();
  // The words of the Rust view that are variables, and the one that was pressed.
  const [variables, setVariables] = useState(NO_VARIABLES);
  const [pressed, setPressed] = useState<Named>();
  // A line of the Rust view that was chosen there. Many lines only give order and belong to no instruction.
  const [picked, setPicked] = useState<number>();
  // The other end, if several lines are chosen.
  const [anchor, setAnchor] = useState<number>();
  const [isCopying, setIsCopying] = useState(false);
  const [editing, setEditing] = useState<Editing>();
  const area = useRef<HTMLDivElement>(null);
  const { address } = view;

  useEffect(() => {
    if (address === undefined) return undefined;
    let isOld = false;
    api.readFunction(address).then((found) => { if (!isOld) setCode(found); }, report);
    return () => { isOld = true; };
  }, [address, version, report]);

  const isRust = codeStyle === 'rust';
  useEffect(() => {
    setRust(undefined);
    setPressed(undefined);
    setPicked(undefined);
    setAnchor(undefined);
    if (!isRust || address === undefined) return undefined;
    let isOld = false;
    api.readRust(address).then((found) => {
      if (isOld) return;
      setRust(found && found.lines);
      setVariables(new Map(found?.variables.map(({ word, id }) => [word, id])));
    }, report);
    return () => { isOld = true; };
  }, [isRust, address, version, report]);

  // The line with the address. A new name must not move the selection.
  const start = code?.start;
  useEffect(() => {
    if (!code || address === undefined) return;
    setPicked(undefined);
    setAnchor(undefined);
    setSelected(Math.max(0, lineAt(code.lines, address)));
    area.current?.focus();
  }, [start, view]);

  const follow = useCallback((target: number) => { void goTo(target); }, [goTo]);
  const line = code?.lines[selected];
  useEffect(() => {
    // While the next function is read, the old one is still here.
    const isHere = code && line && address !== undefined && lineAt(code.lines, address) >= 0;
    markPlace(isHere ? { from: address, address: line.address } : undefined);
    return () => markPlace(undefined);
  }, [code, line, address, markPlace]);

  const rustPlace = rust && line ? picked ?? Math.max(0, nearestLine(rust, line.address)) : -1;
  const rustLine = rust?.[rustPlace];
  /** Where the chosen line leads. A line that only gives order leads nowhere. */
  const target = rustLine?.address === null ? null : line?.target ?? null;
  /** In the other views the same instruction is chosen, or the last one before it. */
  const pick = (place: number, more = false) => {
    setAnchor(more ? anchor ?? rustPlace : undefined);
    setPicked(place);
    const address = rust?.slice(0, place + 1).findLast((line) => line.address !== null)?.address;
    const found = code?.lines.findIndex((line) => line.address === address) ?? -1;
    if (found >= 0) setSelected(found);
  };

  const select = (place: number, more = false) => {
    setAnchor(more ? anchor ?? selected : undefined);
    setSelected(place);
  };

  const range = rangeOf(anchor, rust ? rustPlace : selected);
  const linesIn = ([first, last]: Range) => (rust && code
    ? rustTexts(rust.slice(first, last + 1), code)
    : (code?.lines.slice(first, last + 1) ?? []).map((line) => lineText(line, full)));

  const rename = ({ start, name }: { start: number; name: string }) => setEditing({ what: 'name', address: start, value: name });
  const writeComment = ({ address, comment }: CodeLine) => setEditing({ what: 'comment', address, value: comment ?? '' });

  const nameVariable = ({ word, id }: Named) => {
    if (code) setEditing({ what: 'variable', address: code.start, value: word, id });
  };
  const save = (text: string) => {
    if (!editing || text === editing.value) return;
    // The old name, saved again, would only copy what the file says.
    if (editing.what === 'variable') void setVariable(editing.address, editing.id, text);
    else void (editing.what === 'name' ? setName : setComment)(editing.address, text);
  };
  const titleOf = (editing: Editing) => {
    if (editing.what !== 'variable') {
      return editing.what === 'name' ? t('Name of the function') : t('Comment at {address}', { address: full(editing.address) });
    }
    const name = { name: editing.value };
    switch (kindOfId(editing.id)) {
      case 'structure': return t('Name of the structure {name}', name);
      case 'field': return t('Name of the field {name}', name);
      default: return t('Name of the variable {name}', name);
    }
  };
  const isShared = editing?.what === 'variable' && kindOfId(editing.id) !== 'variable';

  const onKey = (event: KeyboardEvent) => {
    if (!code || !line || event.altKey) return;
    if (isShortcut(event, 'c')) {
      // Text that was marked with the mouse is copied by the browser.
      const marked = getSelection();
      if (marked && !marked.isCollapsed && area.current?.contains(marked.anchorNode)) return;
      event.preventDefault();
      void copy(linesIn(range).join('\n'));
      return;
    }
    if (event.ctrlKey || event.metaKey) return;
    const move = (by: number) => {
      if (rust) {
        pick(Math.min(Math.max(rustPlace + by, 0), rust.length - 1), event.shiftKey);
        return;
      }
      select(Math.min(Math.max(selected + by, 0), code.lines.length - 1), event.shiftKey);
    };
    switch (event.key) {
      case 'ArrowDown': move(1); break;
      case 'ArrowUp': move(-1); break;
      case 'PageDown': move(25); break;
      case 'PageUp': move(-25); break;
      case 'Escape': setAnchor(undefined); break;
      case 'Enter': if (target !== null) follow(target); break;
      case ' ': {
        const place = STYLES.findIndex(([style]) => style === codeStyle);
        setCodeStyle(STYLES[(place + 1) % STYLES.length]![0]);
        break;
      }
      case 'n': rename(code); break;
      case 'v': {
        const first = rustLine && (pressed ?? namedIn(rustLine, variables)[0]);
        if (!first) return;
        nameVariable(first);
        break;
      }
      case ';': writeComment(line); break;
      default: return;
    }
    event.preventDefault();
  };

  /** The ways to try a function out, with the line where the debugger starts to show it. */
  const tryOut = (start: number, line = start): MenuGroups[number] => [
    canCalculate(overview) && { title: t('Open in the emulator'), run: () => show({ page: 'emulator', address: start }) },
    canDebug(overview) && { title: t('Open in the debugger'), run: () => show({ page: 'debugger', address: line }) },
  ];
  const onMenu = (event: MouseEvent) => {
    const found = code && pressedLine(event);
    if (!found) return;
    const { place, at } = found;
    // Several chosen lines stay chosen when one of them is pressed.
    const isInside = place >= range[0] && place <= range[1];
    if (!isInside) (rust ? pick : select)(place);
    const lines = linesIn(isInside ? range : [place, place]);
    // A line of the Rust view that only gives order belongs to no instruction.
    const line = rust ? code.lines.find(({ address }) => address === rust[place]?.address) : code.lines[place];
    const leadsTo = line?.target ?? null;
    const all = rust?.[place] ? namedIn(rust[place], variables) : [];
    const id = (event.target as HTMLElement).dataset.id;
    const named = all.find((named) => named.id === id) ?? all[0];
    const isKnown = !!named && kindOfId(named.id) === 'structure' && !!rust?.[place]?.marks.some(({ id, isKnown }) => id === named.id && isKnown);
    offer(event, [
      [
        leadsTo !== null && { title: t('Go to {name}', { name: line?.note ?? full(leadsTo) }), keys: 'Enter', run: () => follow(leadsTo) },
        line && { title: t('Show in Bytes'), run: () => void showBytes(line.address) },
      ],
      [
        { title: t('Name the function'), keys: 'N', run: () => rename(code) },
        line && { title: t('Write a comment'), keys: ';', run: () => writeComment(line) },
        !!named && { title: t('Change the name {name}', { name: named.word }), keys: 'V', run: () => nameVariable(named) },
        isKnown && { title: t('This is not {name} here', { name: named.word }), run: () => void takeOut(code.start, named.id) },
      ],
      [
        { title: lines.length > 1 ? t('Copy {count} lines', { count: count(lines.length) }) : t('Copy the line'), keys: 'Ctrl+C', run: () => void copy(lines.join('\n')) },
        line && { title: t('Copy the address'), run: () => void copy(full(line.address)) },
        { title: t('Copy for an AI'), run: () => setIsCopying(true) },
      ],
      tryOut(code.start, line?.address),
    ], at);
  };

  const copyParts = (code: FunctionView) => {
    const all = { title: t('The whole function'), facts: functionFacts(overview.machine, code, rust ?? null, full) };
    const lines = linesIn(range);
    const some = {
      title: t('Chosen lines: {count}', { count: count(lines.length) }),
      facts: partFacts(overview.machine, code, lines, !!rust),
    };
    return lines.length > 1 ? [some, all] : [all, some];
  };

  const subject = line && target !== null
    ? { address: target, name: line.note ?? full(target) }
    : code && { address: code.start, name: code.name };

  return (
    <div className="code-page">
      <RowList list="functions" className="functions"
        short={{ title: t('Hide library functions'), hint: t('Functions of the C and C++ libraries that the compiler adds.') }}
        columns={[{ title: t('Name'), order: 'name' }, { title: t('Size'), order: 'size' }, { title: t('Uses'), order: 'uses' }]}
        cells={(row) => <><span title={row.name} className={row.detail ? 'from-library' : ''}>{row.name}</span><span>{hex(row.size)}</span><span>{row.uses}</span></>}
        isCurrent={(row) => row.address === code?.start}
        onOpen={(row) => row.address !== null && show({ page: 'code', address: row.address })}
        menu={({ address, name }) => (address === null ? [] : [
          [{ title: t('Open'), run: () => show({ page: 'code', address }) }, { title: t('Name the function'), run: () => rename({ start: address, name }) }],
          [{ title: t('Copy the name'), run: () => void copy(name) }, { title: t('Copy the address'), run: () => void copy(full(address)) }],
          tryOut(address),
        ])} />
      <Splitter panel="functions" side="left" />
      <div className="code-area" role="group" aria-label={code?.name ?? t('Code')} data-start={code?.start} ref={area} tabIndex={0} onKeyDown={onKey} onContextMenu={onMenu}>
        <div className="code-head">
          <h2>{code?.name ?? t('Code')}</h2>
          {codeStyle === 'list' && <button className="link" aria-pressed={hasBytes} title={t('The bytes of each instruction')}
            onClick={() => setHasBytes(!hasBytes)}>{t(hasBytes ? 'Hide bytes' : 'Show bytes')}</button>}
          <div className="switcher" role="group" aria-label={t('View')}>
            {STYLES.map(([style, title]) => (
              <button key={style} data-style={style} aria-pressed={style === codeStyle} onClick={() => setCodeStyle(style)}>{t(title)}</button>
            ))}
          </div>
        </div>
        {code?.isCut && <div className="notice">{t('This function is very long. Only the first lines are shown.')}</div>}
        {!code
          ? <p className="muted empty">{address === undefined ? t('Choose a function on the left.') : code === null ? t('There is no code here.') : ''}</p>
          : isRust
            ? rust && <RustCode code={code} lines={rust} selected={rustPlace} range={range} variables={variables} pressed={pressed} onPress={setPressed}
                onPick={pick} onFollow={follow} />
          : codeStyle === 'graph'
            ? <Graph code={code} selected={selected} range={range} onSelect={select} onFollow={follow} />
            : <Listing code={code} selected={selected} range={range} onSelect={select} onFollow={follow} />}
      </div>
      {code && subject && <Splitter panel="details" side="right" />}
      {code && subject && <Details code={code} subject={subject} onRename={() => rename(code)} onCopy={() => setIsCopying(true)}
        onCalculate={canCalculate(overview) ? () => show({ page: 'emulator', address: code.start }) : undefined}
        onDebug={canDebug(overview) ? () => show({ page: 'debugger', address: code.lines[selected]?.address ?? code.start }) : undefined}
        help={rust && rustLine && <LineHelp lines={rust} line={rustLine} variables={variables} onName={nameVariable} />} />}
      {code && isCopying && (
        <CopyDialog parts={copyParts(code)} questions={QUESTIONS.map(({ question, title }) => ({ question, title: t(title) }))}
          onClose={() => { setIsCopying(false); area.current?.focus(); }} />
      )}
      {editing && (
        <AskDialog title={titleOf(editing)}
          hint={isShared
            ? t('The name counts in all functions that use the same structure. A name that another structure has already makes both the same. Leave it empty to remove it.')
            : t('Leave it empty to remove it. The inspected file is not changed.')}
          value={editing.value}
          onSave={save}
          onClose={() => { setEditing(undefined); area.current?.focus(); }} />
      )}
    </div>
  );
}

/** The line of an instruction. If it has none, the one that came shortly before it. */
function nearestLine(lines: RustLine[], address: number): number {
  let best = -1;
  lines.forEach((line, place) => {
    if (line.address === null || line.address > address) return;
    if (best < 0 || line.address > lines[best]!.address!) best = place;
  });
  return best;
}
