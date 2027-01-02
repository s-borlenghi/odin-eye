import type { Cell } from '../../api.ts';

/** Names with their values, and what a value could mean. */
export function Values({ cells }: { cells: Cell[] }) {
  return (
    <dl className="values">
      {cells.map(({ name, value, note, isChanged }, place) => (
        <div key={place} className={isChanged ? 'changed' : ''}>
          <dt title={name}>{name}</dt>
          <dd title={value}>{value}</dd>
          {note !== null && <dd className="meaning" title={note}>{note}</dd>}
        </div>
      ))}
    </dl>
  );
}
