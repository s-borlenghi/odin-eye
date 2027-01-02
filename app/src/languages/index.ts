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
  ja: { own: '日本語', title: 'Japanese' },
  ko: { own: '한국어', title: 'Korean' },
} as const;
export type Language = keyof typeof LANGUAGES;
export type Texts = Record<string, string>;

const FILES: Record<Exclude<Language, 'en'>, () => Promise<{ default: Texts }>> = {
  it: () => import('./it.json'),
  es: () => import('./es.json'),
  fr: () => import('./fr.json'),
  de: () => import('./de.json'),
  zh: () => import('./zh.json'),
  ja: () => import('./ja.json'),
  ko: () => import('./ko.json'),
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
  'The notes in {path} are damaged: {reason}', 'The program cannot be started: {reason}', 'The program cannot be joined: {reason}', 'The program cannot be kept under control: {reason}', 'The notes cannot be read: {reason}',
  'The notes cannot be saved: {reason}', 'The browser could not be opened: {reason}.',
  'The import list cannot be read: {reason}.', 'The export list cannot be read: {reason}.',
  'The list of libraries that are loaded later cannot be read: {reason}.',
  'Only the first {count} texts are shown.',
  'The list of shared functions cannot be read: {reason}.', 'The list of names cannot be read: {reason}.',
  'unknown kind of PE file: {kind}', 'this file cannot be opened: {reason}', 'the address {address} is outside of the file',
  'at most {count} bytes can be searched', '"{word}" is not a byte; write for example 48 8B ?? 0?',
];
/** Messages that are always the same, of the Rust part and of `lib/`. */
export const FIXED_MESSAGES = [
  'The start address is outside of the file.',
  'The list of sections does not fit the rest of the file, so the parts that Linux loads are shown.',
  'The text could not be copied.', 'No file is open.', 'No older version is open.', 'This file is too big for notes.',
  'This file has no notes of Odin Eye.', 'These notes belong to another file. The page Compare moves notes to a new version.',
  'The two files are made for different processors.', 'The file is bigger than 1 GB.',
  'The file is not there any more. It was moved, renamed or deleted.', 'This is a folder, not a file.', 'You are not allowed to read this file.',
  'Only code for Intel, AMD and 64-bit ARM processors can be shown.',
  'The emulator only knows the processors of Intel and AMD.',
  'it is empty', 'it is a web page; the download probably failed or was blocked',
  'it is an archive; the program may be inside of it', 'it is an installer package (.msi) or an old Office document',
  'it is a program for macOS', 'it is a PDF document', 'it is a picture',
  'not a program for Windows or Linux', 'there is no PE header where the file says it is',
  'the file ends too early', 'the file is bigger than 4 GB', 'a list in the file is too long to be real',
  'The emulator is not started.', 'The program leaves no room in memory for the emulator.',
  'This is neither a number nor a text in quotation marks.', 'The answer must be a number, for example 0 or 0x1f.',
  'This is no address, for example 0x140001000 or rsp.',
  'This program needs the rights of an administrator. Start Odin Eye as administrator to debug it.',
  'The arguments are too long.', 'The file has changed on the disk. Open it again first.', 'Programs can only be debugged on Windows.',
  'This is a program for Linux. Only programs for Windows can be debugged.', 'The debugger only knows the processors of Intel and AMD.',
  'A library does not run alone. Open the program that uses it.', 'The program of the tutorial is only inside of the app and cannot be run.',
  'The program is not running.', 'This program does not run any more.', 'Values can only be changed while the program is paused.', 'This is no number, for example 5 or 0x1f.',
  'Write an address of the program or the name of a function of the system, for example CreateFileW.', 'There is no code at this address.',
  'No library that is loaded now has this function.', 'No breakpoint can be set here.', 'Write bytes like this: 90 90 c3', 'This memory cannot be changed.',
  'Search for a value first.', 'Write the text to search for.', 'The text must be as long as the one before.', 'The text is too long.',
  'The new text must not be longer than the old one.', 'No more values can be held.', 'This number is too big for the chosen size.',
  'This is no decimal number, for example 99.5.',
  'This is no condition, for example rcx == 5 or u32[rsp+8] > 100.', 'The processor can watch only four places at a time.', 'Nothing is there.',
  'a name in the file does not end', 'there is nothing to search for', 'this is not a number of that size',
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
