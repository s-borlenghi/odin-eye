import type { PageName } from '../../state/workspace.ts';

/** Drawn by us as simple lines, 24 by 24. */
const PATHS: Record<PageName | 'more' | 'about' | 'fold', string> = {
  home: 'M3 11l9-8 9 8v10h-6v-6H9v6H3z',
  overview: 'M4 3h11l5 5v13H4zM8 12h8M8 16h5',
  texts: 'M4 6h16M4 12h16M4 18h10',
  imports: 'M12 3v12M7 10l5 5 5-5M4 20h16',
  exports: 'M12 15V3M7 8l5-5 5 5M4 20h16',
  code: 'M8 6l-6 6 6 6M16 6l6 6-6 6',
  search: 'M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M15.5 15.5L21 21',
  bytes: 'M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z',
  compare: 'M4 4h6v16H4zM14 4h6v16h-6z',
  emulator: 'M7 7h10v10H7zM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4',
  debugger: 'M7 4l13 8-13 8z',
  tutorial: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8',
  guide: 'M12 6c-2-2-5-2-9-2v14c4 0 7 0 9 2 2-2 5-2 9-2V4c-4 0-7 0-9 2zM12 6v14',
  more: 'M5 12h.01M12 12h.01M19 12h.01',
  about: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 11v5M12 8h.01',
  fold: 'M15 6l-6 6 6 6',
};

export function Icon({ name }: { name: keyof typeof PATHS }) {
  return <svg className="symbol" viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d={PATHS[name]} /></svg>;
}
