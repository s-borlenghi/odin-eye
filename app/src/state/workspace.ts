/** What all parts of the window share: the open file, where the user is, and problems. */
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { open, save } from '@tauri-apps/plugin-dialog';
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { api, type AddedNotes, type Overview } from '../api.ts';
import { forgetKept } from './kept.ts';
import { currentLanguage, type Language, loadLanguage, storeLanguage, t } from '../languages/index.ts';
import { fullAddress } from '../lib/format.ts';
import { back, forward, type History, start, visit } from '../lib/history.ts';
import { type PracticeProgress, readPractice, storePractice } from '../guide/practice.ts';
import { copyText } from '../lib/system.ts';
import { forgetRecent, readRecent, rememberRecent } from './recent.ts';

export type PageName =
  'home' | 'overview' | 'code' | 'emulator' | 'debugger' | 'compare' | 'texts' | 'imports' | 'exports' | 'search' | 'bytes' | 'tutorial' | 'guide';
/** How the code of a function is shown. */
export type CodeStyle = 'list' | 'graph' | 'rust';
/** `address` belongs to the code, `position` to the bytes of the file. */
export type View = { page: PageName; address?: number; position?: number };

/** `from` is the address of the view that the line belongs to. */
export type Mark = { from: number; address: number };

export type Workspace = {
  overview?: Overview;
  view: View;
  /** The last function that was open, also while another page is shown. */
  codeAddress?: number;
  codeStyle: CodeStyle;
  setCodeStyle(style: CodeStyle): void;
  /** Whether the bytes of each instruction are shown beside it. */
  hasBytes: boolean;
  setHasBytes(hasBytes: boolean): void;
  busy: string;
  problem: string;
  recent: string[];
  /** Takes a file off the list of recent files. The file itself stays. */
  forget(path: string): void;
  /** Changes when a name or comment changes, so that lists are read again. */
  version: number;
  canGoBack: boolean;
  canGoForward: boolean;
  show(view: View): void;
  /** The code page says which line is chosen, so that going back leads to this line again. */
  markPlace(mark: Mark | undefined): void;
  goBack(): void;
  goForward(): void;
  /** Whether the open program really runs now. */
  isDebugging: boolean;
  setIsDebugging(isDebugging: boolean): void;
  /** Goes to a name or address that the user typed. */
  goToText(text: string): Promise<void>;
  goTo(address: number): Promise<void>;
  /** Shows the bytes of an address, also if it is code. */
  showBytes(address: number): Promise<void>;
  /** The full address as text. */
  full(address: number): string;
  /** Opens a file and then shows a page, or else the overview. */
  openPath(path: string, page?: PageName): Promise<void>;
  chooseFile(page?: PageName): Promise<void>;
  /** How far the user is in the tutorial, and whether its tasks are shown. */
  practice: PracticeProgress;
  changePractice(change: Partial<PracticeProgress>): void;
  /** Opens the program of the tutorial. Says whether it is open now. */
  openPractice(): Promise<boolean>;
  setName(address: number, name: string): Promise<void>;
  setComment(address: number, comment: string): Promise<void>;
  /** Names a variable in the Rust view of a function. */
  setVariable(start: number, id: string, name: string): Promise<void>;
  takeOut(start: number, id: string): Promise<void>;
  /** Asks for an older version of the open file. Nothing if the user changed their mind. */
  chooseOlder(): Promise<string | undefined>;
  /** Names and comments in a file, to keep them or to give them to others. */
  exportNotes(): Promise<void>;
  importNotes(): Promise<void>;
  /** Uses names and comments that were added at once, and says what happened. */
  addNotes(work: Promise<AddedNotes>): Promise<void>;
  report(problem: unknown): void;
  /** Puts a text into the clipboard, and says so. */
  copy(text: string): Promise<void>;
  /** A short message in the bar below. It goes away by itself. */
  message: string;
  say(message: string): void;
  language: Language;
  setLanguage(language: Language): Promise<void>;
};

/** All of them have the same format inside. Any other ending can be opened with "All files". */
const PROGRAMS = [
  'exe', 'dll', 'sys', 'scr', 'cpl', 'ocx', 'drv', 'efi', 'mui', 'ax', 'acm', 'tsp', 'xll', 'node', 'pyd', 'winmd', 'so', 'elf',
];

const NOTES = { name: 'JSON', extensions: ['json'] };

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
  const [history, setHistory] = useState<History<View>>(() => start({ page: 'home' }));
  const [codeAddress, setCodeAddress] = useState<number>();
  const [codeStyle, setCodeStyle] = useState<CodeStyle>('list');
  const [hasBytes, setHasBytes] = useState(false);
  const [isDebugging, setIsDebugging] = useState(false);
  const [busy, setBusy] = useState('');
  const [problem, setProblem] = useState('');
  const [message, say] = useState('');
  const mark = useRef<Mark>(undefined);
  const isOpening = useRef(false);
  const [recent, setRecent] = useState(readRecent);
  const [version, setVersion] = useState(0);
  const [practice, setPractice] = useState(() => ({ ...readPractice(), isOpen: false }));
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

  useEffect(() => {
    if (!message) return undefined;
    // Longer messages need more time.
    const timer = setTimeout(() => say(''), 2000 + message.length * 50);
    return () => clearTimeout(timer);
  }, [message]);

  useEffect(() => {
    if (!isDebugging) return undefined;
    // It can also end while another page is shown.
    const timer = setInterval(() => {
      api.readDebugger().then((found) => { if (!found || ['ended', 'left'].includes(found.state.kind)) setIsDebugging(false); }, report);
    }, 2000);
    return () => clearInterval(timer);
  }, [isDebugging, report]);

  const markPlace = useCallback((next: Mark | undefined) => { mark.current = next; }, []);
  /** Moves in the history, and remembers the chosen line of the code that is left. */
  const move = useCallback((to: (old: History<View>) => History<View>) => {
    setProblem('');
    const left = mark.current;
    if (left) setCodeAddress(left.address);
    setHistory((old) => {
      const next = to(old);
      if (next === old || !left || old.now.page !== 'code' || old.now.address !== left.from) return next;
      const marked = { ...old, now: { ...old.now, address: left.address } };
      return to(marked);
    });
  }, []);

  const show = useCallback((next: View) => {
    move((old) => {
      const same = old.now.page === next.page && old.now.address === next.address
        && old.now.position === next.position;
      // The same place again: no new step, but the page goes there once more.
      return same ? { ...old, now: next } : visit(old, next);
    });
  }, [move]);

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

  const showBytes = useCallback(async (address: number) => {
    try {
      const { position } = await api.goTo(full(address));
      if (position === null) throw new Error(t('This place has no bytes in the file.'));
      show({ page: 'bytes', position });
    } catch (reason) { report(reason); }
  }, [full, show, report]);
  const copy = useCallback(async (text: string) => {
    try {
      await copyText(text);
      say(t('Copied'));
    } catch (reason) { report(reason); }
  }, [report]);
  const forget = useCallback((path: string) => setRecent(forgetRecent(path)), []);

  const openFile = useCallback(async (read: () => Promise<Overview>, page: PageName) => {
    // Two files at the same time would mix.
    if (isOpening.current) return false;
    isOpening.current = true;
    setProblem('');
    setBusy(t('Reading the file…'));
    try {
      const next = await read();
      forgetKept();
      setOverview(next);
      // The program of the old file has ended.
      setIsDebugging(false);
      setCodeAddress(next.main ?? next.start ?? undefined);
      setHistory(start({ page }));
      setVersion((old) => old + 1);
      return true;
    } catch (reason) {
      report(reason);
      return false;
    } finally {
      isOpening.current = false;
      setBusy('');
    }
  }, [report]);
  const openPath = useCallback(async (path: string, page: PageName = 'overview') => {
    if (await openFile(() => api.openFile(path), page)) setRecent(rememberRecent(path));
  }, [openFile]);
  const openPractice = useCallback(() => openFile(api.openPractice, 'overview'), [openFile]);
  const changePractice = useCallback((change: Partial<PracticeProgress>) => {
    setPractice((old) => {
      const next = { ...old, ...change };
      storePractice(next);
      return next;
    });
  }, []);

  const chooseFile = useCallback(async (page?: PageName) => {
    const path = await pickProgram(t('Open a program'));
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

  const addNotes = useCallback(async (work: Promise<AddedNotes>) => {
    try {
      const { added, kept, lost } = await work;
      setProblem('');
      setVersion((old) => old + 1);
      say([
        t('{count} names and comments added', { count: added }),
        ...(kept ? [t('{count} kept as they were', { count: kept })] : []),
        ...(lost ? [t('{count} have no place here', { count: lost })] : []),
      ].join(' · '));
    } catch (reason) { report(reason); }
  }, [report]);
  const exportNotes = useCallback(async () => {
    try {
      const path = await save({ title: t('Export names and comments'), defaultPath: 'odin-eye-notes.json', filters: [NOTES] });
      if (!path) return;
      await api.exportNotes(path);
      say(t('Exported'));
    } catch (reason) { report(reason); }
  }, [report]);
  const importNotes = useCallback(async () => {
    const path = await open({ title: t('Import names and comments'), filters: [NOTES] });
    if (path) await addNotes(api.importNotes(path));
  }, [addNotes]);

  return useMemo(() => ({
    chooseOlder: async () => await pickProgram(t('Open an older version')) ?? undefined,
    exportNotes, importNotes, addNotes,
    overview, view, codeAddress, codeStyle, setCodeStyle, hasBytes, setHasBytes, busy, problem, recent, version, report,
    language, setLanguage, show, markPlace, goToText, showBytes, copy, forget, full,
    openPath, chooseFile, practice, changePractice, openPractice, message, say, isDebugging, setIsDebugging,
    canGoBack: history.past.length > 0,
    canGoForward: history.next.length > 0,
    goBack: () => move(back),
    goForward: () => move(forward),
    goTo: (address) => goToText(full(address)),
    setName: (address, name) => change(api.setName(address, name)),
    setComment: (address, comment) => change(api.setComment(address, comment)),
    setVariable: (start, id, name) => change(api.setVariable(start, id, name)),
    takeOut: (start, id) => change(api.takeOut(start, id)),
  }), [overview, isDebugging, view, history, codeAddress, codeStyle, hasBytes, busy, problem, recent, version, report, language, setLanguage, show, goToText,
    showBytes, copy, forget, full, openPath, chooseFile, practice, changePractice, openPractice, change, message, markPlace, move, exportNotes, importNotes, addNotes]);
}

const pickProgram = (title: string) => open({
  title,
  filters: [
    // Programs for Linux mostly have no ending.
    { name: t('All files'), extensions: ['*'] },
    { name: t('Programs and libraries'), extensions: PROGRAMS },
  ],
});
