import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from 'react';
import { api, type FunctionView, type RustLine } from '../api.ts';
import { AskDialog } from '../components/shared/AskDialog.tsx';
import { CopyDialog } from '../components/shared/CopyDialog.tsx';
import { Details } from '../components/shared/Details.tsx';
import { Graph } from '../components/code/Graph.tsx';
import { LineHelp } from '../components/code/LineHelp.tsx';
import { Listing } from '../components/code/Listing.tsx';
import { RowList } from '../components/shared/RowList.tsx';
import { RustCode } from '../components/code/RustCode.tsx';
import { PRACTICE } from '../guide/practice.ts';
import { t } from '../languages/index.ts';
import { functionFacts, lineText, partFacts, type Question, rustTexts } from '../lib/code/ask.ts';
import { count, hex } from '../lib/format.ts';
import { lineAt, rangeOf } from '../lib/code/range.ts';
import { variablesIn } from '../lib/code/rust.ts';
import { copyText, isShortcut } from '../lib/system.ts';
import { type CodeStyle, useProgram } from '../state/workspace.ts';

type Editing = { what: 'name' | 'comment' | 'variable'; address: number; value: string };

const NO_VARIABLES: ReadonlyMap<string, string> = new Map();

const STYLES: [CodeStyle, string][] = [['list', 'List'], ['graph', 'Graph'], ['rust', 'Rust']];

const QUESTIONS: { question: Question | null; title: string }[] = [
  { question: 'explain', title: 'Explain it' },
  { question: 'name', title: 'Suggest a name' },
  { question: 'rust', title: 'Write it as Rust' },
  { question: null, title: 'Only the code' },
];

export function CodePage() {
  const { overview, markPlace, say, view, version, report, show, goTo, full, setName, setComment, setVariable, codeStyle, setCodeStyle, hasBytes, setHasBytes } = useProgram();
  const [code, setCode] = useState<FunctionView | null>();
  const [selected, setSelected] = useState(0);
  const [rust, setRust] = useState<RustLine[] | null>();
  // The words of the Rust view that are variables, and the one that was pressed.
  const [variables, setVariables] = useState(NO_VARIABLES);
  const [word, setWord] = useState<string>();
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
    setWord(undefined);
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
  const [first, last] = range;
  const chosenLines = () => (rust && code
    ? rustTexts(rust.slice(first, last + 1), code)
    : (code?.lines.slice(first, last + 1) ?? []).map((line) => lineText(line, full)));
  const copyLines = async () => {
    try {
      await copyText(chosenLines().join('\n'));
      say(t('Copied'));
    } catch (reason) { report(reason); }
  };

  const rename = (code: FunctionView) => (
    setEditing({ what: 'name', address: code.start, value: code.name })
  );

  const nameVariable = (word: string) => {
    if (code) setEditing({ what: 'variable', address: code.start, value: word });
  };
  const save = (text: string) => {
    if (!editing || text === editing.value) return;
    const { what, address, value } = editing;
    if (what === 'variable') {
      const id = variables.get(value);
      if (id !== undefined) void setVariable(address, id, text);
    } else {
      // The old name, saved again, would only copy what the file says.
      void (what === 'name' ? setName : setComment)(address, text);
    }
  };
  const titles = {
    name: () => t('Name of the function'),
    comment: (address: number) => t('Comment at {address}', { address: full(address) }),
    variable: (_: number, word: string) => t('Name of the variable {name}', { name: word }),
  };

  const onKey = (event: KeyboardEvent) => {
    if (!code || !line || event.altKey) return;
    if (isShortcut(event, 'c')) {
      // Text that was marked with the mouse is copied by the browser.
      const marked = getSelection();
      if (marked && !marked.isCollapsed && area.current?.contains(marked.anchorNode)) return;
      event.preventDefault();
      void copyLines();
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
        const first = rustLine && (word ?? variablesIn(rustLine.text, variables)[0]);
        if (!first) return;
        nameVariable(first);
        break;
      }
      case ';': setEditing({ what: 'comment', address: line.address, value: line.comment ?? '' }); break;
      default: return;
    }
    event.preventDefault();
  };

  const copyParts = (code: FunctionView) => {
    const all = { title: t('The whole function'), facts: functionFacts(overview.machine, code, rust ?? null, full) };
    const lines = chosenLines();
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
      <RowList list="functions" className="functions" canHide
        columns={[{ title: t('Name'), order: 'name' }, { title: t('Size'), order: 'size' }, { title: t('Uses'), order: 'uses' }]}
        cells={(row) => <><span title={row.name} className={row.detail ? 'from-library' : ''}>{row.name}</span><span>{hex(row.size)}</span><span>{row.uses}</span></>}
        isCurrent={(row) => row.address === code?.start}
        onOpen={(row) => row.address !== null && show({ page: 'code', address: row.address })} />
      <div className="code-area" data-start={code?.start} ref={area} tabIndex={0} onKeyDown={onKey}>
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
            ? rust && <RustCode code={code} lines={rust} selected={rustPlace} range={range} variables={variables} word={word} onWord={setWord}
                onPick={pick} onFollow={follow} />
          : codeStyle === 'graph'
            ? <Graph code={code} selected={selected} range={range} onSelect={select} onFollow={follow} />
            : <Listing code={code} selected={selected} range={range} onSelect={select} onFollow={follow} />}
      </div>
      {code && subject && <Details code={code} subject={subject} onRename={() => rename(code)} onCopy={() => setIsCopying(true)}
        onCalculate={overview.machine === 'ARM64' ? undefined : () => show({ page: 'emulator', address: code.start })}
        onDebug={overview.system !== 'Windows' || overview.machine === 'ARM64' || overview.path === PRACTICE ? undefined : () => show({ page: 'debugger', address: code.lines[selected]?.address ?? code.start })}
        help={rust && rustLine && <LineHelp lines={rust} line={rustLine} variables={variables} onName={nameVariable} />} />}
      {code && isCopying && (
        <CopyDialog parts={copyParts(code)} questions={QUESTIONS.map(({ question, title }) => ({ question, title: t(title) }))}
          onClose={() => { setIsCopying(false); area.current?.focus(); }} />
      )}
      {editing && (
        <AskDialog title={titles[editing.what](editing.address, editing.value)}
          hint={t('Leave it empty to remove it. The inspected file is not changed.')}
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
