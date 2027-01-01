/** Gives the words of a line of Rust their colours. */

export type WordKind = 'mnemonic' | 'register' | 'number' | 'name' | 'keyword' | 'text' | 'other';

const WORDS = /"(?:[^"\\]|\\.)*"|\/\/.*|'(?:at|to)_[0-9a-f]+|\b0x[0-9a-f]+\b|\b\d+(?:\.\d+)?(?:e-?\d+)?\b|[A-Za-z_]\w*!?|\s+|[^\sA-Za-z_"'\d]+|./g;
const KEYWORDS = new Set([
  'as', 'break', 'continue', 'else', 'fn', 'if', 'let', 'loop', 'match', 'mut', 'return', 'while',
]);
const REGISTER = /^(?:[re]?(?:ax|bx|cx|dx|si|di|sp|bp)|[abcd][lh]|(?:si|di|sp|bp)l|r(?:8|9|1[0-5])[dwb]?|xmm\d+|[fg]s)$/;

/** O(n) steps for n letters. */
export function colourWords(line: string): [WordKind, string][] {
  const words = line.match(WORDS) ?? [];
  return words.map((word, place) => [kindOf(word, words[place + 1]), word]);
}

function kindOf(word: string, next?: string): WordKind {
  if (word.startsWith('"')) return 'text';
  if (word.startsWith('//') || word.startsWith("'")) return 'keyword';
  if (/^\d/.test(word)) return 'number';
  if (KEYWORDS.has(word) || word.endsWith('!')) return 'mnemonic';
  if (REGISTER.test(word)) return 'register';
  return /^\w/.test(word) && next?.startsWith('(') ? 'name' : 'other';
}
