/** Everything the page can ask the program behind it. Addresses are counted from the image base. */
import { invoke } from '@tauri-apps/api/core';
import type { WayKind } from './lib/graph.ts';

export type Section = {
  name: string; address: number; memorySize: number; filePosition: number; fileSize: number;
  rights: string; randomness: number | null;
};
export type Sign = { level: 'note' | 'look' | 'warning'; title: string; reason: string; found: string[] };
export type Overview = {
  name: string; path: string; size: number; sha256: string; machine: string; isLibrary: boolean;
  time: number; imageBase: string; addressSize: number; start: number | null;
  functions: number; texts: number; imports: number; libraries: number; exports: number;
  sections: Section[]; signs: Sign[]; problems: string[];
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
  start: number; end: number; name: string; lines: CodeLine[]; blocks: Block[]; isCut: boolean;
  callers: Links; callees: Links;
};

export type RustLine = { depth: number; text: string; address: number | null };

export type Reference = { from: number; name: string; kind: 'call' | 'jump' | 'address' | 'data' };
export type ByteRow = { position: number; address: number | null; bytes: string; text: string };
export type Place = { position: number | null; address: number | null; isCode: boolean };

export type SearchKind =
  'bytes' | 'text' | 'wide' | 'int8' | 'int16' | 'int32' | 'int64' | 'float' | 'double';
export type Hit = { position: number; address: number | null; name: string; bytes: string; isCode: boolean };

export type Task = 'explain' | 'name' | 'rust' | 'program';

export const api = {
  openFile: (path: string) => invoke<Overview>('open_file', { path }),
  findRows: (list: ListName, query: string, order: Order, backwards: boolean) =>
    invoke<number[]>('find_rows', { list, query, order, backwards }),
  readRows: (list: ListName, numbers: number[]) => invoke<Row[]>('read_rows', { list, numbers }),
  readFunction: (address: number) => invoke<FunctionView | null>('read_function', { address }),
  readRust: (address: number) => invoke<RustLine[] | null>('read_rust', { address }),
  readReferences: (address: number) =>
    invoke<{ total: number; rows: Reference[] }>('read_references', { address }),
  readBytes: (position: number, count: number) => invoke<ByteRow[]>('read_bytes', { position, count }),
  goTo: (text: string) => invoke<Place>('go_to', { text }),
  search: (kind: SearchKind, query: string) =>
    invoke<{ rows: Hit[]; isCut: boolean }>('search', { kind, query }),
  setName: (address: number, name: string) => invoke<void>('set_name', { address, name }),
  setComment: (address: number, comment: string) => invoke<void>('set_comment', { address, comment }),
  hasKey: () => invoke<boolean>('has_key'),
  setKey: (key: string) => invoke<void>('set_key', { key }),
  writePrompt: (task: Task, address: number | null) =>
    invoke<string>('write_prompt', { task, address }),
  /** Opens one of two fixed web pages in the browser. */
  openSite: (site: 'project' | 'author') => invoke<void>('open_site', { site }),
  ask: (model: string, prompt: string) => invoke<string>('ask', { model, prompt }),
};
