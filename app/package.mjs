// Makes the files that people download: an installer and a zip file, in `target/package`.
// On GitHub it gets the tag, and stops if it does not belong to this version.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const app = dirname(fileURLToPath(import.meta.url));
const root = dirname(app);
const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
const out = join(target, 'package');
const run = (program, args, folder = root) => execFileSync(program, args, { cwd: folder, stdio: 'inherit' });
const read = (program, args) => execFileSync(program, args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });

const { version } = JSON.parse(readFileSync(join(app, 'src-tauri/tauri.conf.json'), 'utf8'));
const others = [
  JSON.parse(readFileSync(join(app, 'package.json'), 'utf8')).version,
  ...['Cargo.toml', 'app/src-tauri/Cargo.toml'].map((file) => /^version = "(.+)"$/m.exec(readFileSync(join(root, file), 'utf8'))?.[1]),
];
const tag = process.argv[2];
if (others.some((other) => other !== version) || (tag && tag !== `v${version}`)) {
  throw new Error(`The versions differ: ${[version, ...others, tag].join(', ')}`);
}

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const licences = join(out, 'LICENCES.txt');
writeFileSync(licences, licenceTexts());

run('cargo', ['build', '--release', '--locked']);
const extra = join(out, 'extra.json');
writeFileSync(extra, JSON.stringify({ bundle: { resources: { [licences]: 'LICENCES.txt' } } }));
run(process.execPath, [join(app, 'node_modules/@tauri-apps/cli/tauri.js'), 'build', '--config', extra], app);
rmSync(extra);

const setup = `odin-eye-${version}-setup.exe`;
copyFileSync(join(target, `release/bundle/nsis/Odin Eye_${version}_x64-setup.exe`), join(out, setup));

const zip = `odin-eye-${version}-portable.zip`;
const files = ['odin-eye.exe', 'odin-eye-app.exe'];
files.forEach((file) => copyFileSync(join(target, 'release', file), join(out, file)));
// The tar of Windows also writes zip files.
run(join(process.env.SystemRoot, 'System32/tar.exe'), ['-a', '-c', '-f', zip, ...files, 'LICENCES.txt'], out);
files.forEach((file) => rmSync(join(out, file)));

const sums = [setup, zip].map((file) => {
  const sum = createHash('sha256').update(readFileSync(join(out, file))).digest('hex');
  return `${sum}  ${file}\n`;
});
writeFileSync(join(out, 'SHA256SUMS.txt'), sums.join(''));
console.log(`\nMade in ${out}:\n${sums.join('')}`);

/** The licence of this project and of everything that becomes a part of the programs. */
function licenceTexts() {
  const tree = read('cargo', ['tree', '--workspace', '-e', 'normal', '--target', 'x86_64-pc-windows-msvc', '--prefix', 'none', '-f', '{p}']);
  const used = new Set(tree.split('\n').map((line) => line.split(' ').slice(0, 2).join(' ')));
  const { packages } = JSON.parse(read('cargo', ['metadata', '--format-version', '1', '--locked']));
  const parts = packages
    .filter((part) => part.source && used.has(`${part.name} v${part.version}`))
    .map((part) => ({ title: `${part.name} ${part.version}`, licence: part.license, folder: dirname(part.manifest_path) }));
  const lock = JSON.parse(readFileSync(join(app, 'package-lock.json'), 'utf8')).packages;
  for (const [place, part] of Object.entries(lock)) {
    const folder = join(app, place);
    if (place && !part.dev && !part.optional && existsSync(folder)) {
      parts.push({ title: `${place.replace(/.*node_modules\//, '')} ${part.version}`, licence: part.license, folder });
    }
  }
  const texts = parts.map(({ title, licence, folder }) => {
    const names = readdirSync(folder, { withFileTypes: true })
      .filter((file) => file.isFile() && /^(licen[cs]e|copying|notice|copyright)/i.test(file.name));
    const found = names.map(({ name }) => readFileSync(join(folder, name), 'utf8').trim());
    return [`${title} (${licence})`, ...found].join('\n\n');
  });
  const own = readFileSync(join(root, 'LICENSE'), 'utf8').trim();
  return [`odin-eye\n\n${own}`, 'It contains these parts of other people:', ...texts].join(`\n\n${'='.repeat(80)}\n\n`) + '\n';
}
