/** Everything the page can ask the program behind it. Addresses are counted from the image base. */
import { invoke } from '@tauri-apps/api/core';
import type { WayKind } from './lib/code/graph.ts';

export type Section = {
  name: string; address: number; memorySize: number; filePosition: number; fileSize: number;
  rights: string; randomness: number | null;
};
export type Sign = { level: 'note' | 'look' | 'warning'; title: string; reason: string; found: string[] };
export type Overview = {
  name: string; path: string; size: number; sha256: string; system: 'Windows' | 'Linux'; machine: string; isLibrary: boolean;
  /** Null if the compiler wrote something else there. */
  time: number | null;
  imageBase: string; addressSize: number; start: number | null;
  /** Where the code of the author starts, if that is certain. */
  main: number | null;
  functions: number; texts: number; imports: number; libraries: number; exports: number;
  sections: Section[]; signs: Sign[]; problems: string[];
  /** Only what the file says. Nobody checked it. */
  isSigned: boolean; signer: string | null;
};

export type ListName = 'functions' | 'texts' | 'imports' | 'exports';
export type Order = 'place' | 'name' | 'size' | 'uses';
export type Row = { address: number | null; name: string; detail: string; size: number; uses: number };

export type PartKind = 'mnemonic' | 'register' | 'number' | 'name' | 'keyword' | 'other';
export type CodeLine = {
  address: number; bytes: string; parts: [PartKind, string][];
  target: number | null; note: string | null; comment: string | null;
};
export type Block = { first: number; end: number; ways: [number, WayKind][] };
/** The first of them, and how many there are. */
export type Links = { total: number; rows: { address: number; name: string }[] };
export type FunctionView = {
  /** `size` counts all its parts. They need not stand behind each other. */
  start: number; size: number; name: string;
  /** It belongs to a well-known library and not to the author's own code. */
  isKnown: boolean;
  lines: CodeLine[]; blocks: Block[]; isCut: boolean;
  callers: Links; callees: Links;
};

/** A word and what its name belongs to. `id` stays the same when the name changes. */
export type Named = { word: string; id: string };
/** `marks` are the structures and fields, and where they stand in the text. `isKnown`: the
 *  structure or one of its fields has a name from the user. */
export type RustLine = { depth: number; text: string; address: number | null; marks: (Named & { at: number; isKnown: boolean })[] };
export type Rust = { lines: RustLine[]; variables: Named[] };

export type Reference = { from: number; name: string; kind: 'call' | 'jump' | 'address' | 'data' };
export type ByteRow = { position: number; address: number | null; bytes: string; text: string };
export type Place = { position: number | null; address: number | null; isCode: boolean };

export type SearchKind =
  'bytes' | 'text' | 'wide' | 'int8' | 'int16' | 'int32' | 'int64' | 'float' | 'double';
export type Hit = { position: number; address: number | null; name: string; bytes: string; isCode: boolean };

/** A name or place, its value, and what the value could mean. */
export type Cell = { name: string; value: string; note: string | null; isChanged: boolean };
export type CrashReason =
  'null' | 'givenBack' | 'behind' | 'stackFull' | 'onlyReading' | 'noCode' | 'nothing'
  | 'alignment' | 'division' | 'interrupt' | 'exception' | 'tooMuchMemory' | 'unknown';
export type Stop =
  | { kind: 'end'; result: Cell }
  | { kind: 'exit'; code: string }
  | { kind: 'question'; name: string; arguments: Cell[]; isKnown: boolean }
  | { kind: 'crash'; reason: CrashReason; access: 'read' | 'write' | 'run' | null; address: string | null; inside: string | null };
export type MachineView = {
  start: number; name: string; arguments: string[];
  /** The next instruction, or the one where the machine stopped. */
  address: number | null; line: string | null;
  steps: number; canGoBack: boolean; stop: Stop | null; registers: Cell[]; stack: Cell[];
};
export type Move = 'step' | 'over' | 'out' | 'run' | 'to' | 'back';
export type MemoryRow = { address: string; bytes: string; text: string };

/** Why the running program stands still, or how it ended. */
export type DebugState =
  | { kind: 'running' }
  /** The debugger has gone, and the program runs on without it. */
  | { kind: 'left' }
  | { kind: 'paused'; why: 'start' | 'joined' | 'early' | 'breakpoint' | 'ownBreakpoint' | 'step' | 'asked' }
  /** Both values are the same if it only read. */
  | { kind: 'watched'; name: string; old: string; new: string }
  | { kind: 'error'; code: string; access: 'read' | 'write' | 'run' | null; address: string | null; isLast: boolean }
  | { kind: 'ended'; code: string };
/** The open program while it really runs. Addresses in texts are the real ones, numbers those of the file. */
export type DebugView = {
  state: DebugState; arguments: string;
  /** It ran before the debugger came. */
  isJoined: boolean;
  process: number; base: string;
  /** The next instruction, if it belongs to the file. */
  address: number | null;
  /** The function or library where the program is. */
  place: string;
  lines: { address: string; text: string }[];
  /** A function that is called next, or that has just been called. */
  call: { name: string; arguments: Cell[] } | null;
  registers: Cell[]; stack: Cell[];
  frames: { name: string; address: number | null }[];
  threads: number[]; thread: number;
  modules: { name: string; path: string; base: string }[];
  /** The program stops when it uses these places in memory. */
  watched: { address: string; name: string; size: number; isReadToo: boolean }[];
  events: { kind: 'library' | 'thread' | 'threadEnd' | 'text' | 'passed'; text: string }[];
};
export type Process = { id: number; name: string; path: string };
/** Without an address it is a function of a library. With a condition it stops only if that is true. */
export type BreakpointView = { name: string; address: number | null; condition: string };
/** A value in the memory of the running program. */
export type MemorySort = 'u8' | 'u16' | 'u32' | 'u64' | 'f32' | 'f64' | 'text' | 'wide';
export type MemoryQuestion = 'is' | 'any' | 'changed' | 'same' | 'grown' | 'shrunk';
/** `old` is the value at the last search. Without `now`, the memory is gone. */
export type MemoryMatch = { address: string; name: string | null; old: string; now: string | null; isHeld: boolean; size: number };
/** Only the first places are in `rows`. Without `sort`, nothing was searched yet. */
export type MemoryView = { sort: MemorySort | null; count: number; isCut: boolean; rows: MemoryMatch[]; held: MemoryMatch[] };
export type DebugMove = 'step' | 'over' | 'out' | 'to' | 'run';

/** How an older version and the open file compare. The numbers say how many there are. */
export type Comparison = {
  name: string; isSame: boolean; imageBase: string;
  same: number; changed: number; added: number; removed: number;
  imports: number; exports: number; texts: number;
  /** Names and comments that the older version has. */
  notes: number;
};
export type DifferenceKind = 'changed' | 'added' | 'removed' | 'imports' | 'exports' | 'texts';
/** `old` and `new` say where a function is in the older and in the open file. */
export type Difference = { old: number | null; new: number | null; name: string; likeness: number | null; isNew: boolean };
export type DifferentLine = { change: 'same' | 'removed' | 'added'; depth: number; text: string; address: number | null };
/** What happened to names and comments that came from elsewhere. */
export type AddedNotes = { added: number; kept: number; lost: number };

export const api = {
  openFile: (path: string) => invoke<Overview>('open_file', { path }),
  /** The program of the tutorial, which is inside of the app. */
  openPractice: () => invoke<Overview>('open_practice'),
  findRows: (list: ListName, query: string, order: Order, backwards: boolean, isShort: boolean) =>
    invoke<number[]>('find_rows', { list, query, order, backwards, isShort }),
  readRows: (list: ListName, numbers: number[]) => invoke<Row[]>('read_rows', { list, numbers }),
  readFunction: (address: number) => invoke<FunctionView | null>('read_function', { address }),
  readRust: (address: number) => invoke<Rust | null>('read_rust', { address }),
  readReferences: (address: number) =>
    invoke<{ total: number; rows: Reference[] }>('read_references', { address }),
  readBytes: (position: number, count: number) => invoke<ByteRow[]>('read_bytes', { position, count }),
  goTo: (text: string) => invoke<Place>('go_to', { text }),
  search: (kind: SearchKind, query: string) =>
    invoke<{ rows: Hit[]; isCut: boolean }>('search', { kind, query }),
  setName: (address: number, name: string) => invoke<void>('set_name', { address, name }),
  takeOut: (start: number, id: string) => invoke<void>('take_out', { function: start, id }),
  setVariable: (start: number, id: string, name: string) => invoke<void>('set_variable', { function: start, id, name }),
  setComment: (address: number, comment: string) => invoke<void>('set_comment', { address, comment }),
  exportNotes: (path: string) => invoke<void>('export_notes', { path }),
  importNotes: (path: string) => invoke<AddedNotes>('import_notes', { path }),
  openOlder: (path: string) => invoke<Comparison | null>('open_older', { path }),
  readComparison: () => invoke<Comparison | null>('read_comparison'),
  findDifferences: (kind: DifferenceKind, query: string) =>
    invoke<{ rows: Difference[]; total: number }>('find_differences', { kind, query }),
  readDifference: (difference: Difference) =>
    invoke<DifferentLine[]>('read_difference', { old: difference.old, new: difference.new }),
  takeNotes: () => invoke<AddedNotes>('take_notes'),
  startMachine: (address: number, given: string[]) => invoke<MachineView>('start_machine', { address, arguments: given }),
  readMachine: () => invoke<MachineView | null>('read_machine'),
  moveMachine: (how: Move, to: number | null) => invoke<MachineView>('move_machine', { how, to }),
  answerMachine: (answer: string) => invoke<MachineView>('answer_machine', { answer }),
  lookMachine: (place: string) => invoke<MemoryRow[]>('look_machine', { place }),
  /** Really runs the open program. Only after the user has agreed. */
  startDebugger: (given: string, isHidden: boolean) => invoke<DebugView>('start_debugger', { arguments: given, isHidden }),
  readDebugger: () => invoke<DebugView | null>('read_debugger'),
  moveDebugger: (how: DebugMove, to: number | null) => invoke<DebugView>('move_debugger', { how, to }),
  pauseDebugger: () => invoke<DebugView>('pause_debugger'),
  /** The programs that run now: all of them, and those that come from the open file. */
  listProcesses: () => invoke<Process[]>('list_processes'),
  readCopies: () => invoke<Process[]>('read_copies'),
  /** Stops a running program and becomes its debugger. Only after the user has agreed. */
  joinDebugger: (id: number, isHidden: boolean) => invoke<DebugView>('join_debugger', { id, isHidden }),
  leaveDebugger: () => invoke<DebugView>('leave_debugger'),
  stopDebugger: () => invoke<void>('stop_debugger'),
  /** `place`: a full address of the file, or the name of a function of a library. */
  setBreakpoint: (place: string, isOn: boolean) => invoke<BreakpointView[]>('set_breakpoint', { place, isOn }),
  readBreakpoints: () => invoke<BreakpointView[]>('read_breakpoints'),
  showThread: (id: number) => invoke<DebugView>('show_thread', { id }),
  setRegister: (name: string, value: string) => invoke<DebugView>('set_register', { name, value }),
  lookDebugger: (place: string) => invoke<MemoryRow[]>('look_debugger', { place }),
  writeDebugger: (place: string, bytes: string) => invoke<DebugView>('write_debugger', { place, bytes }),
  searchMemory: (sort: MemorySort, question: MemoryQuestion, value: string, isNew: boolean) =>
    invoke<MemoryView>('search_memory', { sort, question, value, isNew }),
  readMatches: () => invoke<MemoryView>('read_matches'),
  changeMemory: (address: string, value: string) => invoke<MemoryView>('change_memory', { address, value }),
  holdMemory: (address: string, isHeld: boolean) => invoke<MemoryView>('hold_memory', { address, isHeld }),
  /** Without a size, as much as fits at this address. */
  watchMemory: (place: string, size: number | null, isReadToo: boolean, isOn: boolean) =>
    invoke<DebugView>('watch_memory', { place, size, isReadToo, isOn }),
  setCondition: (place: string, condition: string) => invoke<BreakpointView[]>('set_condition', { place, condition }),
  /** Opens one of two fixed web pages in the browser. */
  openSite: (site: 'project' | 'author') => invoke<void>('open_site', { site }),
};
