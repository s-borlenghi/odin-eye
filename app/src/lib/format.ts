/** Writes addresses, sizes and dates. */
import type { Reference } from '../api.ts';
import { currentLanguage, t } from '../languages/index.ts';

/** The full address, as other tools show it. The image base is hexadecimal text. */
export function fullAddress(address: number, imageBase: string, addressSize: number): string {
  const bits = addressSize * 8;
  const place = BigInt.asUintN(bits, BigInt(`0x${imageBase}`) + BigInt(address));
  return place.toString(16).padStart(8, '0');
}

export function hex(value: number, digits = 1): string {
  return value.toString(16).padStart(digits, '0');
}

export function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
}

export function count(value: number): string {
  return value.toLocaleString(currentLanguage());
}

/** How a place uses an address. */
export function kindOfUse(kind: Reference['kind']): string {
  switch (kind) {
    case 'call': return t('call');
    case 'jump': return t('jump');
    case 'address': return t('address');
    case 'data': return t('data');
  }
}

/** The build date. Many compilers write a check number there instead. Some of them say so. */
export function buildDate(seconds: number | null, now = Date.now()): string {
  if (seconds === null) return t('not given: there is only a check number');
  const time = seconds * 1000;
  if (seconds === 0) return t('not given');
  if (time < Date.UTC(1993, 0) || time > now) return t('not a real date');
  return new Date(time).toISOString().slice(0, 10);
}
