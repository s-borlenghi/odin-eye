import type { ReactNode } from 'react';
import type { Language } from '../../languages/index.ts';

/** Our own small flags: Windows shows letters instead of the flags of its emoji. */
export function Flag({ language }: { language: Language }) {
  return <svg className="flag" viewBox="0 0 30 20" width="21" height="14" aria-hidden="true">{FLAGS[language]}</svg>;
}

/** Three stripes, beside each other. */
const upright = (...colours: string[]) => colours.map((colour, n) => (
  <rect key={colour} x={n * 10} width="10" height="20" fill={colour} />
));

const STAR = 'M0-1 .225-.309H.951L.363.118.588.809 0 .382-.588.809-.363.118-.951-.309H-.225z';
/** Position, size and turn of the five stars. */
const STARS = [[5, 5, 3, 0], [10, 2, 1, 23], [12, 4, 1, 46], [12, 7, 1, 70], [10, 9, 1, 21]];

const FLAGS: Record<Language, ReactNode> = {
  en: <>
    <path fill="#012169" d="M0 0h30v20H0z" />
    <path stroke="#fff" strokeWidth="4" d="m0 0 30 20M30 0 0 20" />
    <path stroke="#c8102e" strokeWidth="1.6" d="m0 0 30 20M30 0 0 20" />
    <path stroke="#fff" strokeWidth="6.6" d="M15 0v20M0 10h30" />
    <path stroke="#c8102e" strokeWidth="4" d="M15 0v20M0 10h30" />
  </>,
  it: upright('#008c45', '#f4f5f0', '#cd212a'),
  es: <><path fill="#aa151b" d="M0 0h30v20H0z" /><path fill="#f1bf00" d="M0 5h30v10H0z" /></>,
  fr: upright('#002654', '#fff', '#ce1126'),
  de: <><path fill="#000" d="M0 0h30v7H0z" /><path fill="#d00" d="M0 6.67h30v7H0z" /><path fill="#ffce00" d="M0 13.33h30V20H0z" /></>,
  zh: <>
    <path fill="#ee1c25" d="M0 0h30v20H0z" />
    {STARS.map(([x, y, size, turn]) => (
      <path key={`${x} ${y}`} fill="#ff0" d={STAR} transform={`translate(${x} ${y}) rotate(${turn}) scale(${size})`} />
    ))}
  </>,
  ja: <><path fill="#fff" d="M0 0h30v20H0z" /><circle cx="15" cy="10" r="6" fill="#bc002d" /></>,
  ko: <>
    <path fill="#fff" d="M0 0h30v20H0z" />
    <g transform="rotate(33.7 15 10)">
      <path fill="#cd2e3a" d="M10 10a5 5 0 0 1 10 0z" />
      <path fill="#0047a0" d="M20 10a5 5 0 0 1-10 0z" />
      <circle cx="12.5" cy="10" r="2.5" fill="#cd2e3a" />
      <circle cx="17.5" cy="10" r="2.5" fill="#0047a0" />
    </g>
    {/* The four signs around it, too small here for their gaps. */}
    {[[6.5, 4.3, -56], [23.5, 4.3, 56], [6.5, 15.7, 56], [23.5, 15.7, -56]].map(([x, y, turn]) => (
      <path key={`${x} ${y}`} stroke="#000" strokeWidth=".8" d="M-2-1.3h4M-2 0h4M-2 1.3h4" transform={`translate(${x} ${y}) rotate(${turn})`} />
    ))}
  </>,
};
