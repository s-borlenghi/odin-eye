/** Says in words why the emulator stopped. */
import type { CrashReason, Stop } from '../../api.ts';
import { t } from '../../languages/index.ts';

const CRASHES: Record<CrashReason, { title: string }> = {
  null: { title: 'The program would crash here. It uses the address {address}, where nothing can ever be. Probably a pointer was never set, or a function gave back 0 and nobody checked it.' },
  givenBack: { title: 'This is a mistake in the program. It uses the memory at {address}, which it has given back before. The system does not always notice this, and attackers can use it.' },
  behind: { title: 'This is a mistake in the program. The address {address} is behind the end of the memory that it asked for. The system does not always notice this, and attackers can use it.' },
  stackFull: { title: 'The program would crash here, because the stack is full. Probably a function calls itself without an end.' },
  onlyReading: { title: 'The program would crash here. It writes to {address}, which can only be read.' },
  noCode: { title: 'The program would crash here. It goes to {address}, but there is data and no code that may run.' },
  nothing: { title: 'The program would crash here. It uses the address {address}, where nothing is.' },
  alignment: { title: 'The program would crash here. This instruction needs an address that can be divided by 16, and {address} cannot.' },
  division: { title: 'The program would crash here. It divides by 0, or the result is too big.' },
  interrupt: { title: 'The program stops itself here. Compilers write this where the program must never come, and some programs use it to find a debugger.' },
  exception: { title: 'The program reports an error here. The emulator cannot follow what happens after it.' },
  tooMuchMemory: { title: 'The emulator cannot go on: the program uses more memory than it gives. This says nothing bad about the program.' },
  unknown: { title: 'The emulator cannot go on: it does not know this instruction. This says nothing bad about the program.' },
};

/** What happened, and what can be learned from it. */
export function explainStop(stop: Stop): string[] {
  switch (stop.kind) {
    case 'end': return [
      t('The function is at its end. Its result is {result}.', { result: stop.result.value }),
      // For an address, this is the text or the function that stands there.
      ...(stop.result.note ? [stop.result.note] : []),
    ];
    case 'exit': return [t('The program ends itself with the number {code}.', { code: stop.code })];
    case 'question': return [
      t('The program calls {name}. Nothing leaves the emulator, so the function is not really called. What should its result be?', { name: stop.name }),
      ...(stop.isKnown ? [] : [t('It is not known how many arguments it has. The first ones are shown.')]),
    ];
    case 'crash': {
      const text = t(CRASHES[stop.reason].title, { address: stop.address ?? '' });
      return stop.inside ? [text, t('It happens inside of {name}, which the program calls here.', { name: stop.inside })] : [text];
    }
  }
}
