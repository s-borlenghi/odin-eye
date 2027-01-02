import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import { test } from 'node:test';
import { GROUPS, LESSONS, WORDS } from '../src/guide/lessons.ts';
import { CHAPTERS, TASKS } from '../src/guide/practice.ts';
import {
  FIXED_MESSAGES, LANGUAGES, MESSAGES, pickLanguage, type Texts,
} from '../src/languages/index.ts';

const root = new URL('../../', import.meta.url);
/** With the same line ends everywhere: git on Windows writes other ones. */
const read = (path: string) => readFileSync(new URL(path, root), 'utf8').replaceAll('\r\n', '\n');
/** Texts between single quotes. */
const quoted = (code: string) => [...code.matchAll(/'((?:[^'\\\n]|\\.)*)'/g)].map(([, text]) => text!.replaceAll("\\'", "'"));

function textsOfPages(): string[] {
  const files = globSync('app/src/{components,pages,lib,state}/**/*.{ts,tsx}', { cwd: root }).map((file) => read(file.replaceAll('\\', '/')));
  const code = [...files, read('app/src/App.tsx')].join('\n').replace(/^import .*$/gm, '');
  // Given to t() directly, or as a title that is translated where it is drawn.
  const direct = [...code.matchAll(/\bt\(\s*(?:[^'()]*\? )?('(?:[^'\\\n]|\\.)*')(?: : ('[^'\n]*'))?/g)]
    .flatMap(([, first, second]) => quoted(`${first} ${second ?? ''}`));
  const titles = [...code.matchAll(/(?:title|hint|detail|warning|look|note|code|emulator|debugger|bytes): ('(?:[^'\\\n]|\\.)*')/g)].flatMap(([, text]) => quoted(text!));
  // Keys have the same names everywhere. What the mouse does has not.
  const mouse = [...code.matchAll(/keys: '([^']*(?:click|wheel))'/g)].map(([, text]) => text!);
  const pairs = [...code.matchAll(/\['[a-z0-9-]+', ('[A-Z][^'\n]*')/g)].flatMap(([, text]) => quoted(text!));
  return [...direct, ...titles, ...mouse, ...pairs].filter((text) => /[A-Za-z]/.test(text))
    // The lines of a symbol.
    .filter((text) => !/^M\d/.test(text));
}

function textsOfGuide(): string[] {
  const parts = LESSONS.flatMap(({ parts }) => parts).flatMap((part) => {
    switch (part.kind) {
      case 'text': case 'warning': return [part.text];
      case 'list': return part.items;
      // The left side can be code or a key, which is the same in all languages.
      case 'table': return part.rows.map(([, meaning]) => meaning);
      case 'image': return [part.alt, ...part.points];
      case 'try': return [part.text, ...part.to.map(({ title }) => title)];
      case 'question': return [part.question, part.answer];
      case 'code': return [];
    }
  });
  return [...LESSONS.flatMap(({ title, goal }) => [title, goal]), ...parts, ...WORDS.map(([, meaning]) => meaning)];
}

const tasks = [...CHAPTERS.map(({ title }) => title), ...GROUPS.map(({ title }) => title), ...TASKS.flatMap(({ title, text, steps, found, done }) => (
  // An answer of one word is the name of a function.
  [title, text, ...steps.map((step) => step.text), found, ...(done.kind === 'choice' ? done.options.filter((option) => option.includes(' ')) : [])]
))];
const signs = [...read('src/analysis/recognise/signs.rs').split('#[cfg(test)]')[0]!
  .matchAll(/"((?:[^"\\]|\\.)*)",?\n/g)].map(([, text]) => text!).filter((text) => /^[A-Z].* /.test(text));
const wanted = [...new Set([...textsOfPages(), ...textsOfGuide(), ...tasks, ...signs, ...Object.values(LANGUAGES).map(({ title }) => title), ...MESSAGES, ...FIXED_MESSAGES])];
const optional = new Set([
  ...LESSONS.flatMap(({ parts }) => parts).flatMap((part) => (part.kind === 'table' ? part.rows.map(([name]) => name) : [])),
  ...WORDS.map(([word]) => word),
]);
const holes = (text: string) => [...text.matchAll(/\{\w+\}/g)].map(([hole]) => hole).sort();

for (const language of Object.keys(LANGUAGES).filter((name) => name !== 'en')) {
  test(`every text exists in ${language}`, () => {
    const texts = JSON.parse(read(`app/src/languages/${language}.json`)) as Texts;
    assert.deepEqual(wanted.filter((text) => !texts[text]), [], 'missing');
    assert.deepEqual(Object.keys(texts).filter((text) => !wanted.includes(text) && !optional.has(text)), [], 'not used any more');
    for (const [text, translated] of Object.entries(texts)) assert.deepEqual(holes(translated), holes(text), text);
  });
}

test('no page writes English words without translating them', () => {
  const files = globSync('app/src/{components,pages}/**/*.tsx', { cwd: root });
  for (const file of files) {
    const code = read(file.replaceAll('\\', '/')).replace(/\/\*\*?.*?\*\/|\/\/ .*$/gms, '');
    assert.deepEqual(code.match(/`[A-Z][a-z]+[^a-zA-Z`][^`]*`|\?[^:?\n]*: '[A-Z][a-z]+'\}|<i>\{kind\}/g) ?? [], [], file);
  }
});

test('the messages of the Rust part are still the same', () => {
  const code = ['app/src/lib/system.ts', 'src/pe/error.rs', 'src/pe/other.rs', 'src/analysis/search.rs', 'src/analysis/program.rs', 'src/analysis/versions/compare.rs', 'src/pe/contents.rs', 'src/elf/mod.rs', 'src/elf/header.rs', 'debugger/src/windows/process.rs',
    ...['commands', 'debug', 'machine', 'notes', 'session', 'values', 'versions'].map((name) => `app/src-tauri/src/${name}.rs`)].map(read).join('\n');
  // The first words are enough: values are written in another way there.
  const plain = code.replaceAll('\\"', '"');
  for (const message of [...MESSAGES, ...FIXED_MESSAGES]) {
    const longest = message.split(/\{\w+\}/).sort((a, b) => b.length - a.length)[0]!;
    assert.ok(plain.includes(longest), message);
  }
});

test('the language of the computer is used until the user chooses', () => {
  assert.equal(pickLanguage(null, ['it-IT', 'en-US']), 'it');
  assert.equal(pickLanguage(null, ['ja-JP', 'zh-CN']), 'zh');
  assert.equal(pickLanguage(null, ['ja-JP']), 'en');
  assert.equal(pickLanguage('de', ['it-IT']), 'de');
  assert.equal(pickLanguage('constructor', ['fr']), 'fr');
});
