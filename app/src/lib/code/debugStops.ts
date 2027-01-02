/** Says in words why the running program stands still. */
import type { DebugState } from '../../api.ts';
import { t } from '../../languages/index.ts';

const PAUSES: Record<Extract<DebugState, { kind: 'paused' }>['why'], { title: string }> = {
  start: { title: 'The program is loaded and stands before its first instruction. This is mostly code of the compiler; the author\'s code comes later. Set breakpoints, then let it run.' },
  joined: { title: 'The debugger has joined, and the whole program stands still. Look at the calls at the right to see what it was doing. Then set breakpoints, or let it run.' },
  early: { title: 'The program stands in a function that runs before its first instruction. Most programs have only code of the compiler here, but malware likes to hide in this place.' },
  breakpoint: { title: 'The program reached a breakpoint.' },
  ownBreakpoint: { title: 'The program itself called the debugger here. Some programs do this to find out whether someone is watching.' },
  step: { title: 'The step is done.' },
  asked: { title: 'You paused the program. Often it waits inside of the system then: look at the calls at the right to see where it came from.' },
};
const ERRORS: Partial<Record<string, { title: string }>> = {
  '0xc0000094': { title: 'The program divides by 0.' },
  '0xc0000095': { title: 'The result of a division is too big.' },
  '0xc000001d': { title: 'This is no instruction that the processor knows.' },
  '0xc0000096': { title: 'This instruction is only allowed for the system itself.' },
  '0xc00000fd': { title: 'The stack is full. Probably a function calls itself without an end.' },
  '0xc0000374': { title: 'The system found damaged memory. The mistake happened earlier: the program wrote behind the end of a block, or gave it back twice.' },
  '0xc0000409': { title: 'The program ended itself because something was damaged, for example its stack, or because it found a mistake.' },
  '0x80000001': { title: 'The program touched a page of memory that was watched. Programs also use this to find a debugger.' },
};
const ACCESS = {
  read: { title: 'The program reads from {address}, where it may not.' },
  write: { title: 'The program writes to {address}, where it may not.' },
  run: { title: 'The program goes to {address}, where no code may run.' },
};
/** Nothing is ever at the first addresses. */
const FIRST_REAL = 0x10000n;

/** What happened, and what can be learned from it. */
export function explainDebug(state: DebugState): string[] {
  switch (state.kind) {
    case 'running': return [t('The program is running. Use its window, or pause it.')];
    case 'left': return [t('The debugger has left the program. It runs on without it.')];
    case 'paused': return [t(PAUSES[state.why].title)];
    case 'watched': return [state.old === state.new
      ? t('The program used {name}. The value is still {value}.', { name: state.name, value: state.new })
      : t('The program changed {name} from {old} to {new}.', { name: state.name, old: state.old, new: state.new })];
    case 'ended': {
      const reason = ERRORS[state.code];
      return [t('The program has ended with the number {code}.', { code: state.code }), ...(reason ? [t(reason.title)] : [])];
    }
    case 'error': {
      const { code, access, address, isLast } = state;
      const known = access && address ? t(ACCESS[access].title, { address }) : ERRORS[code] && t(ERRORS[code].title);
      return [
        known || t('The system reports the error {code}.', { code }),
        ...(access && address && BigInt(address) < FIRST_REAL ? [t('Probably a pointer was never set, or a function gave back 0 and nobody checked it.')] : []),
        isLast ? t('The program did not handle the error. It ends when it goes on.') : t('The program may be prepared for this. Let it go on to find out. If you change a register first, it tries the same place again.'),
      ];
    }
  }
}
