/** What the right mouse button offers. The place that was pressed says it, and the menu shows it. */
import type { MouseEvent as PageMouseEvent } from 'react';

export type MenuItem = { title: string; /** The key that does the same. */ keys?: string; run(): void };
/** Items that belong together. What is not possible now is left out. */
export type MenuGroups = (MenuItem | false | null | undefined)[][];
type Offer = { groups: MenuItem[][]; at?: Element };

const offers = new WeakMap<Event, Offer>();

/** With `at` the menu opens there, for the key that opens menus. */
export function offer(event: PageMouseEvent, groups: MenuGroups, at?: Element) {
  offers.set(event.nativeEvent, { groups: cleanGroups(groups), at });
}

export const offered = (event: Event): Offer => offers.get(event) ?? { groups: [] };

export const cleanGroups = (groups: MenuGroups): MenuItem[][] => (
  groups.map((group) => group.filter((item) => !!item)).filter((group) => group.length > 0)
);

/** The code line that was pressed. The key that opens menus means the chosen one, and `at` is set. */
export function pressedLine(event: PageMouseEvent): { place: number; at?: Element } | undefined {
  const pressed = (event.target as Element).closest('[data-place]');
  const chosen = pressed || event.button === 2 ? null : event.currentTarget.querySelector('.line.selected');
  const line = pressed ?? chosen;
  return line ? { place: Number(line.getAttribute('data-place')), at: chosen ?? undefined } : undefined;
}

/** Where a box of this size stays inside of the window. */
export const keepInside = (place: number, size: number, room: number) => Math.max(4, Math.min(place, room - size - 4));

/** The item that an arrow key leads to. At the end it starts again. */
export function nextItem(key: string, now: number, count: number): number | undefined {
  switch (key) {
    case 'ArrowDown': return (now + 1) % count;
    case 'ArrowUp': return (Math.max(now, 0) + count - 1) % count;
    case 'Home': return 0;
    case 'End': return count - 1;
    default: return undefined;
  }
}
