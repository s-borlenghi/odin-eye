// Makes the files that people download for the system it runs on, in `target/package`.
// On GitHub it gets the tag, and stops if it does not belong to this version.
import { execFileSync, spawn } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const app = dirname(dirname(fileURLToPath(import.meta.url)));
const root = dirname(app);
const target = resolve(root, process.env.CARGO_TARGET_DIR || 'target');
const out = join(target, 'package');
const run = (program, args, folder = root) => execFileSync(program, args, { cwd: folder, stdio: 'inherit' });
const read = (program, args) => execFileSync(program, args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });

const { version } = JSON.parse(readFileSync(join(app, 'src-tauri/tauri.conf.json'), 'utf8'));
const others = [
  JSON.parse(readFileSync(join(app, 'package.json'), 'utf8')).version,
  ...['Cargo.toml', 'debugger/Cargo.toml', 'app/src-tauri/Cargo.toml'].map((file) => /^version = "(.+)"$/m.exec(readFileSync(join(root, file), 'utf8'))?.[1]),
];
const tag = process.argv[2];
if (others.some((other) => other !== version) || (tag && tag !== `v${version}`)) {
  throw new Error(`The versions differ: ${[version, ...others, tag].join(', ')}`);
}

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const licences = join(out, 'LICENCES.txt');
writeFileSync(licences, licenceTexts());

// The app for macOS runs on both kinds of Mac.
const MACS = ['aarch64-apple-darwin', 'x86_64-apple-darwin'];
const system = { win32: 'windows', darwin: 'macos', linux: 'linux' }[process.platform];
const name = (rest) => join(out, `odin-eye-${version}-${system}${rest}`);
const isMac = system === 'macos';
const ending = system === 'windows' ? '.exe' : '';

const build = ['build', '--release', '--locked'];
if (isMac) {
  for (const target of MACS) run('cargo', [...build, '--target', target]);
  run('lipo', ['-create', '-output', join(out, 'odin-eye'), ...MACS.map((mac) => join(target, mac, 'release/odin-eye'))]);
} else {
  run('cargo', build);
  copyFileSync(join(target, `release/odin-eye${ending}`), join(out, `odin-eye${ending}`));
}

const extra = join(out, 'extra.json');
writeFileSync(extra, JSON.stringify({ bundle: { resources: { [licences]: 'LICENCES.txt' } } }));
const bundles = { windows: 'nsis', macos: 'app,dmg', linux: 'appimage,deb' }[system];
const forMac = isMac ? ['--target', 'universal-apple-darwin'] : [];
run(process.execPath, [
  join(app, 'node_modules/@tauri-apps/cli/tauri.js'), 'build', '--config', extra, '--bundles', bundles, ...forMac,
], app);
rmSync(extra);

const made = join(target, isMac ? 'universal-apple-darwin/release' : 'release');
const take = (kind, end, rest) => {
  const folder = join(made, 'bundle', kind);
  const file = readdirSync(folder).find((file) => file.includes(`_${version}_`) && file.endsWith(end));
  if (!file) throw new Error(`There is no ${end} in ${folder}.`);
  copyFileSync(join(folder, file), name(rest));
};
const files = [`odin-eye${ending}`, 'LICENCES.txt'];
if (system === 'windows') {
  take('nsis', '-setup.exe', '-setup.exe');
  copyFileSync(join(made, 'odin-eye-app.exe'), join(out, 'odin-eye-app.exe'));
  files.push('odin-eye-app.exe');
  // The tar of Windows also writes zip files.
  run(join(process.env.SystemRoot, 'System32/tar.exe'), ['-a', '-c', '-f', name('-portable.zip'), ...files], out);
} else {
  if (isMac) take('dmg', '.dmg', '.dmg');
  if (!isMac) take('appimage', '.AppImage', '.AppImage');
  if (!isMac) take('deb', '.deb', '.deb');
  run('tar', ['-czf', name('-command-line.tar.gz'), ...files], out);
}
files.forEach((file) => rmSync(join(out, file)));
if (process.env.CI && system === 'windows') checkInstaller(name('-setup.exe'));

// On GitHub nobody looks at the app, so at least see that it starts and stays open.
if (process.env.CI) await start(join(made, isMac ? 'bundle/macos/Odin Eye.app/Contents/MacOS/odin-eye-app' : `odin-eye-app${ending}`));
console.log(`\nMade in ${out}:\n${readdirSync(out).join('\n')}`);

/** Programs belong to "Program Files", or to "Programs" of one user. Only on GitHub: this installs the app. */
function checkInstaller(setup) {
  const places = {
    '/AllUsers': join(process.env.ProgramFiles, 'Odin Eye'),
    '/CurrentUser': join(process.env.LOCALAPPDATA, 'Programs/Odin Eye'),
  };
  for (const [mode, folder] of Object.entries(places)) {
    run(setup, ['/S', mode]);
    if (!existsSync(join(folder, 'odin-eye-app.exe'))) throw new Error(`${mode} did not install to ${folder}.`);
    // With _? it does not copy itself first, so that this waits for its end. It only understands that
    // without quotes, which Node adds because of the space in the folder.
    const remove = join(folder, 'uninstall.exe');
    execFileSync(remove, ['/S', mode, `_?=${folder}`], { argv0: `"${remove}"`, windowsVerbatimArguments: true, stdio: 'inherit' });
    if (existsSync(join(folder, 'odin-eye-app.exe'))) throw new Error(`${folder} was not removed.`);
    rmSync(folder, { recursive: true, force: true });
    console.log(`Installed to ${folder}, and removed again.`);
  }
}

async function start(program) {
  const running = spawn(program, { stdio: 'inherit' });
  const ended = await new Promise((done) => {
    running.once('error', done);
    running.once('exit', (code, signal) => done(`it ended with ${code ?? signal}`));
    setTimeout(done, 10_000);
  });
  running.kill();
  if (ended) throw new Error(`The app does not start: ${ended}`);
}

/** The licence of this project and of everything that becomes a part of the programs. */
function licenceTexts() {
  const tree = read('cargo', ['tree', '--workspace', '-e', 'normal', '--prefix', 'none', '-f', '{p}']);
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
