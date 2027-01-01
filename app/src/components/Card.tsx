import type { ReactNode } from 'react';

type Props = { title: string; action?: ReactNode; children: ReactNode };

/** A box with a title. `action` stands at the right end of the title. */
export function Card({ title, action, children }: Props) {
  return (
    <section className="card">
      <header><h2>{title}</h2>{action}</header>
      {children}
    </section>
  );
}
