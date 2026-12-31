/** What all parts of the window share: the open file, where the user is, and problems. */
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open } from '@tauri-apps/plugin-dialog';
import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import { api, type Overview } from './api.ts';
import { currentLanguage, type Language, loadLanguage, storeLanguage, t } from './languages/index.ts';
import { fullAddress } from './lib/format.ts';
import { back, forward, type History, start, visit } from './lib/history.ts';
import { readRecent, rememberRecent } from './recent.ts';

export type PageName =
  'overview' | 'code' | 'texts' | 'imports' | 'exports' | 'search' | 'bytes' | 'assistant' | 'guide';
/** How the code of a function is shown. */
export type CodeStyle = 'list' | 'graph' | 'rust';
/** `address` belongs to the code, `position` to the bytes of the file. */
export type View = { page: PageName; address?: number; position?: number };

export type Workspace = {
  overview?: Overview;
  view: View;
  /** The last function that was open, also while another page is shown. */
  codeAddress?: number;
  codeStyle: CodeStyle;
  setCodeStyle(style: CodeStyle): void;
  busy: string;
  problem: string;
  recent: string[];
  /** Changes when a name or comment changes, so that lists are read again. */
  version: number;
  canGoBack: boolean;
  canGoForward: boolean;
  show(view: View): void;
  goBack(): void;
  goForward(): void;
  /** Goes to a name or address that the user typed. */
  goToText(text: string): Promise<void>;
  goTo(address: number): Promise<void>;
  /** The full address as text. */
  full(address: number): string;
  /** Opens a file and then shows a page, or else the overview. */
  openPath(path: string, page?: PageName): Promise<void>;
  chooseFile(page?: PageName): Promise<void>;
  setName(address: number, name: string): Promise<void>;
  setComment(address: number, comment: string): Promise<void>;
  report(problem: unknown): void;
  language: Language;
  setLanguage(language: Language): Promise<void>;
};

/** All of them have the same format inside. Any other ending can be opened with "All files". */
const PROGRAMS = [
  'exe', 'dll', 'sys', 'scr', 'cpl', 'ocx', 'drv', 'efi', 'mui', 'ax', 'acm', 'tsp', 'xll', 'node', 'pyd', 'winmd',
];

const Context = createContext<Workspace | undefined>(undefined);
export const WorkspaceProvider = Context.Provider;

export function useWorkspace(): Workspace {
  const workspace = useContext(Context);
  if (!workspace) throw new Error('This part stands outside of the workspace.');
  return workspace;
}

/** For the pages that are only shown while a file is open. */
export function useProgram(): Workspace & { overview: Overview } {
  const workspace = useWorkspace();
  if (!workspace.overview) throw new Error('No file is open.');
  return { ...workspace, overview: workspace.overview };
}

export function useNewWorkspace(): Workspace {
  const [overview, setOverview] = useState<Overview>();
  const [history, setHistory] = useState<History<View>>(() => start({ page: 'overview' }));
  const [codeAddress, setCodeAddress] = useState<number>();
  const [codeStyle, setCodeStyle] = useState<CodeStyle>('list');
  const [busy, setBusy] = useState('');
  const [problem, setProblem] = useState('');
  const [recent, setRecent] = useState(readRecent);
  const [version, setVersion] = useState(0);
  const [language, showLanguage] = useState(currentLanguage);

  const report = useCallback((reason: unknown) => {
    setProblem(reason instanceof Error ? reason.message : String(reason));
  }, []);

  const setLanguage = useCallback(async (next: Language) => {
    try {
      await loadLanguage(next);
      storeLanguage(next);
      // Everything that uses the workspace is drawn again with the new texts.
      showLanguage(next);
    } catch (reason) { report(reason); }
  }, [report]);

  const view = history.now;
  useEffect(() => {
    if (view.page === 'code' && view.address !== undefined) setCodeAddress(view.address);
  }, [view]);

  const show = useCallback((next: View) => {
    setProblem('');
    setHistory((old) => {
      const same = old.now.page === next.page && old.now.address === next.address
        && old.now.position === next.position;
      return same ? old : visit(old, next);
    });
  }, []);

  const goToText = useCallback(async (text: string) => {
    try {
      const { address, position, isCode } = await api.goTo(text);
      if (isCode && address !== null) show({ page: 'code', address });
      else if (position !== null) show({ page: 'bytes', position });
    } catch (reason) { report(reason); }
  }, [show, report]);

  const full = useCallback((address: number) => (
    overview ? fullAddress(address, overview.imageBase, overview.addressSize) : ''
  ), [overview]);

  const openPath = useCallback(async (path: string, page: PageName = 'overview') => {
    setProblem('');
    setBusy(t('Reading the file…'));
    try {
      const next = await api.openFile(path);
      setOverview(next);
      setCodeAddress(next.start ?? undefined);
      setHistory(start({ page }));
      setVersion((old) => old + 1);
      setRecent(rememberRecent(path));
    } catch (reason) { report(reason); } finally { setBusy(''); }
  }, [report]);

  const chooseFile = useCallback(async (page?: PageName) => {
    const path = await open({
      title: t('Open a program'),
      filters: [
        { name: t('Windows programs'), extensions: PROGRAMS },
        { name: t('All files'), extensions: ['*'] },
      ],
    });
    if (path) await openPath(path, page);
  }, [openPath]);

  useEffect(() => {
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      const path = payload.type === 'drop' ? payload.paths[0] : undefined;
      if (path) void openPath(path);
    });
    return () => { void listening.then((stop) => stop()); };
  }, [openPath]);

  const change = useCallback(async (work: Promise<void>) => {
    try {
      await work;
      setVersion((old) => old + 1);
    } catch (reason) { report(reason); }
  }, [report]);

  return useMemo(() => ({
    overview, view, codeAddress, codeStyle, setCodeStyle, busy, problem, recent, version, report,
    language, setLanguage, show, goToText, full,
    openPath, chooseFile,
    canGoBack: history.past.length > 0,
    canGoForward: history.next.length > 0,
    goBack: () => setHistory(back),
    goForward: () => setHistory(forward),
    goTo: (address) => goToText(full(address)),
    setName: (address, name) => change(api.setName(address, name)),
    setComment: (address, comment) => change(api.setComment(address, comment)),
  }), [overview, view, history, codeAddress, codeStyle, busy, problem, recent, version, report, language, setLanguage, show, goToText,
    full, openPath, chooseFile, change]);
}
