/** What can be tried out with a file. */
import type { Overview } from '../api.ts';
import { PRACTICE } from '../guide/practice.ts';
import { SYSTEM } from './system.ts';

type File = Pick<Overview, 'machine' | 'system' | 'path'>;

/** The emulator knows the processors of Intel and AMD. */
export const canCalculate = ({ machine }: File) => machine !== 'ARM64';

/** The debugger exists only for Windows. */
export const hasDebugger = (system = SYSTEM) => system === 'windows';

/** The program of the tutorial is no file on the disk, so it cannot run. */
export const canDebug = (file: File, system = SYSTEM) => (
  hasDebugger(system) && canCalculate(file) && file.system === 'Windows' && file.path !== PRACTICE
);
