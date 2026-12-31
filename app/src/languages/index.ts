/**
 * The languages of the app. The English text itself is the key, so the pages stay readable, and a
 * text without a translation is shown in English. A test finds texts that are missing in a file.
 */
export const LANGUAGES = {
  en: { own: 'English', title: 'English' },
  it: { own: 'Italiano', title: 'Italian' },
  es: { own: 'Español', title: 'Spanish' },
  fr: { own: 'Français', title: 'French' },
  de: { own: 'Deutsch', title: 'German' },
  zh: { own: '简体中文', title: 'Simplified Chinese' },
} as const;
export type Language = keyof typeof LANGUAGES;
export type Texts = Record<string, string>;

const FILES: Record<Exclude<Language, 'en'>, () => Promise<{ default: Texts }>> = {
  it: () => import('./it.json'),
  es: () => import('./es.json'),
  fr: () => import('./fr.json'),
  de: () => import('./de.json'),
  zh: () => import('./zh.json'),
};
const KEY = 'language';

let language: Language = 'en';
let texts: Texts = {};

export const currentLanguage = () => language;

const isLanguage = (name: string): name is Language => Object.hasOwn(LANGUAGES, name);

/** What the user chose, or else the first language of the computer that the app knows. */
export function pickLanguage(stored: string | null, wanted: readonly string[]): Language {
  if (stored && isLanguage(stored)) return stored;
  return wanted.map((name) => name.split('-')[0]!.toLowerCase()).find(isLanguage) ?? 'en';
}

export const firstLanguage = () => pickLanguage(localStorage.getItem(KEY), navigator.languages);
export const storeLanguage = (next: Language) => localStorage.setItem(KEY, next);

/** Reads the texts of a language. The pages must be drawn again after it. */
export async function loadLanguage(next: Language): Promise<void> {
  texts = next === 'en' ? {} : (await FILES[next]()).default;
  language = next;
  document.documentElement.lang = next;
}

/** A text in the language of the user. `{name}` stands for a value. */
export function t(text: string, values: Record<string, string | number> = {}): string {
  return fill(texts[text] ?? text, values);
}

const fill = (text: string, values: Record<string, string | number>) => (
  text.replace(/\{(\w+)\}/g, (whole, name: string) => String(values[name] ?? whole))
);

/** Messages of the Rust part that contain a value. */
export const MESSAGES = [
  '"{text}" is no name or address here.', 'Cannot search: {reason}.',
  'The notes in {path} are damaged: {reason}', 'The notes cannot be read: {reason}',
  'The notes cannot be saved: {reason}', 'The browser could not be opened: {reason}.',
  'The import list cannot be read: {reason}.', 'The export list cannot be read: {reason}.',
  'Only the first {count} texts are shown.', 'The key cannot be read: {reason}',
  'The key cannot be stored: {reason}', 'The key cannot be used: {reason}',
  'Claude reported an error: {reason}', 'The question could not be sent: {reason}',
  'unknown kind of PE file: {kind}', 'not a Windows program: {reason}', 'the address {address} is outside of the file',
  'at most {count} bytes can be searched', '"{word}" is not a byte; write for example 48 8B ?? 0?',
];
/** Messages of the Rust part that are always the same. */
export const FIXED_MESSAGES = [
  'No file is open.', 'The file is bigger than 1 GB.', 'Only code for Intel and AMD processors can be shown.',
  'it is empty', 'it is a web page; the download probably failed or was blocked',
  'it is an archive; the program may be inside of it', 'it is an installer package (.msi) or an old Office document',
  'it is a program for Linux', 'it is a program for macOS', 'it is a PDF document', 'it is a picture',
  'not a program file (it does not start with MZ)', 'there is no PE header where the file says it is',
  'the file ends too early', 'the file is bigger than 4 GB', 'a list in the file is too long to be real',
  'a name in the file does not end', 'there is nothing to search for', 'this is not a number of that size',
  'There is no function here.', 'Open a function first.', 'The question is too long. Remove a part of it.',
  'Store an API key in the settings first.', 'The API key is not accepted.', 'Too many questions. Wait a moment.',
  'Claude did not answer in time.', 'Claude cannot be reached. Is the internet working?',
  'Claude did not want to answer this. Try a smaller part or other words.',
];
const PATTERNS = MESSAGES.map((text) => ({
  text,
  pattern: new RegExp(`^${text.replace(/[.*+?^$()[\]\\|]/g, '\\$&').replace(/\{(\w+)\}/g, '(?<$1>.*)')}$`, 's'),
}));

/** Translates a message of the Rust part, and the reason inside of it. Others stay as they are. */
export function tell(message: string): string {
  if (texts[message]) return texts[message];
  for (const { text, pattern } of PATTERNS) {
    const values = pattern.exec(message)?.groups;
    if (values) return t(text, values.reason ? { ...values, reason: tell(values.reason) } : values);
  }
  return message;
}
