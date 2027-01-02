/** Gives the words of a line of Rust their colours, and finds those that can have another name. */

import type { Named, RustLine } from '../../api.ts';

export type WordKind = 'mnemonic' | 'register' | 'number' | 'name' | 'keyword' | 'text' | 'other';

const WORDS = /"(?:[^"\\]|\\.)*"|\/\/.*|'(?:at|to)_[0-9a-f]+|\b0x[0-9a-f]+\b|\b\d+(?:\.\d+)?(?:e-?\d+)?\b|[A-Za-z_]\w*!?|\s+|[^\sA-Za-z_"'\d]+|./g;
const KEYWORDS = new Set([
  'as', 'break', 'continue', 'else', 'fn', 'if', 'let', 'loop', 'match', 'mut', 'return', 'struct', 'while',
]);
const REGISTER = /^(?:[re]?(?:ax|bx|cx|dx|si|di|sp|bp)|[abcd][lh]|(?:si|di|sp|bp)l|r(?:8|9|1[0-5])[dwb]?|[xy]?mm\d+|float_\d|[fg]s|[xwqdsvhb](?:[12]?\d|3[01])|lr)(?:_\d+)?$/;

/** O(n) steps for n letters. */
export function colourWords(line: string): [WordKind, string][] {
  const words = line.match(WORDS) ?? [];
  return words.map((word, place) => [kindOf(word, words[place + 1]), word]);
}

/** A part of a line, with an `id` if it can have another name. */
export type Word = { kind: WordKind; word: string; id?: string };

/** The same word can be a variable here and a field there, so the place decides first. */
export function wordsIn({ text, marks }: RustLine, variables: ReadonlyMap<string, string>): Word[] {
  let at = 0;
  return colourWords(text).map(([kind, word]) => {
    const mark = marks.find((mark) => mark.at === at);
    at += word.length;
    const id = mark?.id ?? variables.get(word);
    return id === undefined ? { kind, word } : { kind, word, id };
  });
}

/** What can have another name in a line, each one once: ecx can be a part of the variable rcx. */
export function namedIn(line: RustLine, variables: ReadonlyMap<string, string>): Named[] {
  const found = new Map<string, Named>();
  for (const { word, id } of wordsIn(line, variables)) {
    if (id !== undefined && !found.has(id)) found.set(id, { word, id });
  }
  return [...found.values()];
}

export type NamedKind = 'structure' | 'field' | 'variable';

export function kindOfId(id: string): NamedKind {
  if (id.startsWith('struct ')) return 'structure';
  return id.startsWith('field ') ? 'field' : 'variable';
}

function kindOf(word: string, next?: string): WordKind {
  if (word.startsWith('"')) return 'text';
  if (word.startsWith('//') || word.startsWith("'")) return 'keyword';
  if (/^\d/.test(word)) return 'number';
  if (KEYWORDS.has(word) || word.endsWith('!')) return 'mnemonic';
  if (REGISTER.test(word)) return 'register';
  if (/^field_[0-9a-f]+$/.test(word)) return 'name';
  return /^\w/.test(word) && next?.startsWith('(') ? 'name' : 'other';
}
