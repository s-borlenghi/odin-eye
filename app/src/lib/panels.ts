/** The widths of the panels beside the code. The user can change them, and they stay. */

export const PANELS = {
  functions: { usual: 294, least: 200 },
  details: { usual: 280, least: 220 },
  values: { usual: 340, least: 270 },
};
export type Panel = keyof typeof PANELS;

/** So much of the window can one panel have. The styles say the same. */
const MOST = 0.38;

export function allowedWidth(panel: Panel, width: number, windowWidth: number): number {
  const most = Math.max(PANELS[panel].least, windowWidth * MOST);
  return Math.round(Math.min(Math.max(width, PANELS[panel].least), most));
}

const keyOf = (panel: Panel) => `panel-${panel}`;

export function readWidth(panel: Panel): number {
  const width = Number(localStorage.getItem(keyOf(panel)));
  return allowedWidth(panel, width > 0 ? width : PANELS[panel].usual, innerWidth);
}

/** Without a width the panel gets its usual one. */
export function storeWidth(panel: Panel, width?: number): number {
  if (width === undefined) localStorage.removeItem(keyOf(panel));
  else localStorage.setItem(keyOf(panel), String(allowedWidth(panel, width, innerWidth)));
  showWidth(panel);
  return readWidth(panel);
}

function showWidth(panel: Panel) {
  const width = Number(localStorage.getItem(keyOf(panel)));
  const { style } = document.documentElement;
  // A width that is no number leaves the usual one of the styles.
  if (width > 0) style.setProperty(`--${keyOf(panel)}`, `${width}px`);
  else style.removeProperty(`--${keyOf(panel)}`);
}

export function showWidths() {
  for (const panel of Object.keys(PANELS) as Panel[]) showWidth(panel);
}
