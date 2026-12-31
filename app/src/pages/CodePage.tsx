import { type KeyboardEvent, useCallback, useEffect, useRef, useState } from 'react';
import { api, type FunctionView } from '../api.ts';
import { AskDialog } from '../components/AskDialog.tsx';
import { Details } from '../components/Details.tsx';
import { Graph } from '../components/Graph.tsx';
import { Listing } from '../components/Listing.tsx';
import { RowList } from '../components/RowList.tsx';
import { hex } from '../lib/format.ts';
import { useProgram } from '../workspace.ts';

type Editing = { what: 'name' | 'comment'; address: number; value: string };

export function CodePage() {
  const { view, version, report, show, goTo, full, setName, setComment } = useProgram();
  const [code, setCode] = useState<FunctionView | null>();
  const [selected, setSelected] = useState(0);
  const [isGraph, setIsGraph] = useState(false);
  const [editing, setEditing] = useState<Editing>();
  const area = useRef<HTMLDivElement>(null);
  const { address } = view;

  useEffect(() => {
    if (address === undefined) return undefined;
    let isOld = false;
    api.readFunction(address).then((found) => { if (!isOld) setCode(found); }, report);
    return () => { isOld = true; };
  }, [address, version, report]);

  // The last line that starts at or before the address. A new name must not move the selection.
  const start = code?.start;
  useEffect(() => {
    if (!code || address === undefined) return;
    const after = code.lines.findIndex((line) => line.address > address);
    setSelected(after < 0 ? code.lines.length - 1 : Math.max(0, after - 1));
    area.current?.focus();
  }, [start, address]);

  const follow = useCallback((target: number) => { void goTo(target); }, [goTo]);
  const line = code?.lines[selected];

  const rename = (code: FunctionView) => (
    setEditing({ what: 'name', address: code.start, value: code.name })
  );

  const onKey = (event: KeyboardEvent) => {
    if (!code || !line || event.ctrlKey || event.altKey) return;
    const move = (by: number) => setSelected(Math.min(Math.max(selected + by, 0), code.lines.length - 1));
    switch (event.key) {
      case 'ArrowDown': move(1); break;
      case 'ArrowUp': move(-1); break;
      case 'PageDown': move(25); break;
      case 'PageUp': move(-25); break;
      case 'Enter': if (line.target !== null) follow(line.target); break;
      case ' ': setIsGraph(!isGraph); break;
      case 'n': rename(code); break;
      case ';': setEditing({ what: 'comment', address: line.address, value: line.comment ?? '' }); break;
      default: return;
    }
    event.preventDefault();
  };

  const subject = line && line.target !== null
    ? { address: line.target, name: line.note ?? full(line.target) }
    : code && { address: code.start, name: code.name };

  return (
    <div className="code-page">
      <RowList list="functions" className="functions"
        columns={[{ title: 'Name', order: 'name' }, { title: 'Size', order: 'size' }, { title: 'Uses', order: 'uses' }]}
        cells={(row) => <><span title={row.name}>{row.name}</span><span>{hex(row.size)}</span><span>{row.uses}</span></>}
        isCurrent={(row) => row.address === code?.start}
        onOpen={(row) => row.address !== null && show({ page: 'code', address: row.address })} />
      <div className="code-area" ref={area} tabIndex={0} onKeyDown={onKey}>
        <div className="code-head">
          <h2>{code?.name ?? 'Code'}</h2>
          <div className="switcher" role="group" aria-label="View">
            <button aria-pressed={!isGraph} onClick={() => setIsGraph(false)}>List</button>
            <button aria-pressed={isGraph} onClick={() => setIsGraph(true)}>Graph</button>
          </div>
        </div>
        {code?.isCut && <div className="notice">This function is very long. Only the first lines are shown.</div>}
        {!code
          ? <p className="muted empty">{address === undefined ? 'Choose a function on the left.' : code === null ? 'There is no code here.' : ''}</p>
          : isGraph
            ? <Graph code={code} selected={selected} onSelect={setSelected} onFollow={follow} />
            : <Listing code={code} selected={selected} onSelect={setSelected} onFollow={follow} />}
      </div>
      {code && subject && <Details code={code} subject={subject} onRename={() => rename(code)} />}
      {editing && (
        <AskDialog title={editing.what === 'name' ? 'Name of the function' : `Comment at ${full(editing.address)}`}
          hint="Leave it empty to remove it. The inspected file is not changed."
          value={editing.value}
          onSave={(text) => {
            // The old name, saved again, would only copy what the file says.
            if (text !== editing.value) {
              void (editing.what === 'name' ? setName : setComment)(editing.address, text);
            }
          }}
          onClose={() => { setEditing(undefined); area.current?.focus(); }} />
      )}
    </div>
  );
}
