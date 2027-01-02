import type { Cell } from '../../api.ts';

type Props = { cells: Cell[]; /** For values that the user may change. */ onChange?(cell: Cell): void; canChange?(cell: Cell): boolean };

/** Names with their values, and what a value could mean. */
export function Values({ cells, onChange, canChange }: Props) {
  return (
    <dl className="values">
      {cells.map((cell, place) => {
        const { name, value, note, isChanged } = cell;
        return <div key={place} className={isChanged ? 'changed' : ''}>
          <dt title={name}>{name}</dt>
          <dd title={value}>{onChange && canChange?.(cell) ? <button onClick={() => onChange(cell)}>{value}</button> : value}</dd>
          {note !== null && <dd className="meaning" title={note}>{note}</dd>}
        </div>;
      })}
    </dl>
  );
}
