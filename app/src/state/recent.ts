/** The files that were opened last. Only this computer knows them. */

const KEY = 'recent-files';
const MOST = 6;

export function readRecent(): string[] {
  try {
    const paths: unknown = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(paths) ? paths.filter((path) => typeof path === 'string') : [];
  } catch {
    return [];
  }
}

export function forgetRecent(path: string): string[] {
  const paths = readRecent().filter((other) => other !== path);
  localStorage.setItem(KEY, JSON.stringify(paths));
  return paths;
}

export function rememberRecent(path: string): string[] {
  const paths = [path, ...readRecent().filter((other) => other !== path)].slice(0, MOST);
  localStorage.setItem(KEY, JSON.stringify(paths));
  return paths;
}
