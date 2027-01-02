import { memo } from 'react';
import type { CodeLine } from '../../api.ts';

/** One instruction in colours, with the name or text that it refers to. */
export const CodeText = memo(function CodeText({ line, onFollow }: {
  line: CodeLine; onFollow(address: number): void;
}) {
  const { parts, target, note, comment } = line;
  return <>
    <span className="instruction">
      {parts.map(([kind, text], place) => <span key={place} className={kind}>{text}</span>)}
    </span>
    {target !== null && note && (
      <button className={note.startsWith('"') ? 'hint text' : 'hint'} tabIndex={-1} title={note}
        onClick={(event) => { event.stopPropagation(); onFollow(target); }}>{note}</button>
    )}
    {comment && <span className="comment">; {comment}</span>}
  </>;
});
