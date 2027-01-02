// Publishes a new version: finds its number from the commit messages, writes it everywhere, makes a
// tag and pushes it. GitHub then builds the installer and publishes it.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { fileURLToPath } from 'node:url';

const STEPS = ['major', 'minor', 'patch'] as const;
export type Step = (typeof STEPS)[number];

/** Every place that holds the version, and how often. The part in brackets stays. */
const PLACES: [file: string, place: RegExp, count: number][] = [
  ['Cargo.toml', /^(version = ")[^"]+/gm, 1],
  ['Cargo.lock', /(name = "odin-eye(?:-app|-debugger)?"\r?\nversion = ")[^"]+/g, 3],
  ['debugger/Cargo.toml', /^(version = ")[^"]+/gm, 1],
  ['app/package.json', /^( {2}"version": ")[^"]+/gm, 1],
  ['app/package-lock.json', /("name": "odin-eye-app",\s+"version": ")[^"]+/g, 2],
  ['app/src-tauri/Cargo.toml', /^(version = ")[^"]+/gm, 1],
  ['app/src-tauri/tauri.conf.json', /^( {2}"version": ")[^"]+/gm, 1],
];

/** Something new or gone is a bigger step than a fix. A major version is always decided by a person. */
export function stepFor(messages: string[]): Step {
  return messages.some((message) => /^(Add|Remove):/.test(message)) ? 'minor' : 'patch';
}

export function nextVersion(version: string, step: Step): string {
  const numbers = version.split('.').map(Number);
  const place = STEPS.indexOf(step);
  return numbers.map((number, i) => (i < place ? number : i === place ? number + 1 : 0)).join('.');
}

export function writeVersion(root: string, version: string) {
  const changed = PLACES.map(([file, place, count]) => {
    const path = join(root, file);
    const text = readFileSync(path, 'utf8');
    if (text.match(place)?.length !== count) throw new Error(`The version was not found in ${file}.`);
    return [path, text.replace(place, (_, before: string) => before + version)] as const;
  });
  // Only when all of them are fine.
  for (const [path, text] of changed) writeFileSync(path, text);
}

async function release(root: string, wanted?: string) {
  const git = (...args: string[]) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim();
  if (wanted && !STEPS.includes(wanted as Step)) throw new Error('Use: run release, or add patch, minor or major.');
  if (git('branch', '--show-current') !== 'main') throw new Error('Switch to main first.');
  if (git('status', '--porcelain')) throw new Error('Commit your changes first.');
  git('fetch', '--quiet', '--tags', 'origin');
  if (git('rev-list', 'HEAD..origin/main')) throw new Error('GitHub has newer commits. Run git pull first.');

  const last = git('describe', '--tags', '--abbrev=0', '--match', 'v*');
  const messages = git('log', '--format=%s', `${last}..HEAD`).split('\n').filter(Boolean);
  if (!messages.length) throw new Error(`Nothing has changed since ${last}.`);
  const version = nextVersion(last.slice(1), (wanted as Step | undefined) ?? stepFor(messages));
  const tag = `v${version}`;

  console.log(`\n${last} -> ${tag}\n${messages.map((message) => `  ${message}`).join('\n')}\n`);
  const input = createInterface({ input: process.stdin, output: process.stdout });
  const answer = await input.question(`Publish ${tag} on GitHub? (y/n) `);
  input.close();
  if (answer.trim().toLowerCase() !== 'y') return console.log('Nothing was changed.');

  writeVersion(root, version);
  git('commit', '--quiet', '-am', `Release: ${version}`);
  git('tag', tag);
  // Both or none: a tag without its commit would publish something that is not in main.
  git('push', '--quiet', '--atomic', 'origin', 'main', tag);
  console.log(`GitHub builds ${tag} now. In some minutes it is at https://github.com/s-borlenghi/odin-eye/releases`);
}

if (import.meta.main) {
  const root = join(dirname(fileURLToPath(import.meta.url)), '../..');
  await release(root, process.argv[2]).catch((error: Error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
