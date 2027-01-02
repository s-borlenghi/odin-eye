/**
 * The tutorial: tasks with a small program that was written for it (`app/practice/practice.rs`).
 * Each task says what to find, where to look, and how the app knows that it is done. How it looks
 * is decided in `PracticePanel`.
 */
import type { CodeStyle, PageName } from '../state/workspace.ts';

/** The app shows this instead of a folder, because the program is inside of the app. */
export const PRACTICE = 'practice.exe';

/** Counted from the image base. A test of the Rust part checks that they still fit the program. */
export const PLACES = {
  start: 0x1134,
  isRight: 0x10e8,
  remember: 0x10f4,
  uncover: 0x10c2,
  wrongText: 0x20cb,
  registryImport: 0x2000,
};

/** What the user has open. */
export type Situation = {
  page: PageName;
  style: CodeStyle;
  /** The function in the code. */
  start?: number;
  /** The name of the function that the task is about. */
  name?: string;
  /** What the emulator gave back. */
  result?: { start: number; value: string };
};

export type Done =
  | { kind: 'open'; start: number }
  | { kind: 'style'; style: CodeStyle }
  | { kind: 'answer'; answers: string[] }
  | { kind: 'choice'; options: string[]; right: number }
  | { kind: 'result'; start: number; value: string }
  | { kind: 'named'; start: number };

/** `at` are places on the page, as CSS. The last one that exists is shown. */
export type Where = { page: PageName; at: string[] };

export type Task = { title: string; text: string; hint: string; where: Where[]; done: Done; found: string };

const at = (address: number) => `[data-address="${address}"]`;
const CODE = '.code-area .long-list';

export const TASKS: Task[] = [
  {
    title: 'The first look',
    text: 'Open the Overview. From how many libraries does this program take functions?',
    hint: 'The number stands at the top of the page, in the last of the four boxes.',
    where: [{ page: 'overview', at: ['.stats > :last-child'] }],
    done: { kind: 'answer', answers: ['2'] },
    found: 'Two libraries and only six functions: this program cannot do much. The signs below show nothing unusual. That does not mean that it is harmless, so you look for yourself.',
  },
  {
    title: 'Follow a text',
    text: 'Programs talk to their users. Open the texts and choose the message about a wrong number. Then press the place at the right that uses it.',
    hint: 'Type "wrong" in the filter. After you choose the text, its use stands at the right.',
    where: [{ page: 'texts', at: [at(PLACES.wrongText), '.details li button'] }],
    done: { kind: 'open', start: PLACES.start },
    found: 'You stand in the function that shows this message. One text was enough to find the important place. This works in nearly every program.',
  },
  {
    title: 'Read it as Rust',
    text: 'Machine code is hard to read. Show this function as Rust.',
    hint: 'The three buttons above the code switch the view. The space key does it too.',
    where: [{ page: 'code', at: ['[data-style="rust"]'] }],
    done: { kind: 'style', style: 'rust' },
    found: 'Read only the calls first, from the top to the bottom. A question is shown, something is read, something is checked, and then there are two ways: right or wrong. Now you know the plan of the program.',
  },
  {
    title: 'Find the decision',
    text: 'One function decides whether the number is right. The "if" above "That is right." looks at its result. Open this function.',
    hint: 'Look at the line directly above that "if", and double-click the call in it.',
    where: [{ page: 'code', at: [CODE, `.details ${at(PLACES.isRight)}`] }],
    done: { kind: 'open', start: PLACES.isRight },
    found: 'The function gets one value, compares it and gives back yes or no. Such a check is often very small, but everything depends on it.',
  },
  {
    title: 'Read the secret',
    text: 'Which number does this function accept? Write it as a normal number.',
    hint: 'Numbers with 0x are hexadecimal. 0x520 is 5 × 256 + 2 × 16.',
    where: [{ page: 'code', at: [CODE] }],
    done: { kind: 'answer', answers: ['1312', '0x520', '520h'] },
    found: 'You did not guess the number, you read it. That is why a program must never keep a password like this.',
  },
  {
    title: 'Prove it',
    text: 'A guess needs proof. Press Calculate, write your number as the first argument, then press Start and Run. The result must be 1.',
    hint: 'If the result is 0, the number was another one. Press Start again after you change it.',
    where: [
      { page: 'emulator', at: ['.emulator form button', '[data-move="run"]'] },
      { page: 'code', at: ['[data-tour="calculate"]'] },
    ],
    done: { kind: 'result', start: PLACES.isRight, value: '1' },
    found: '1 means yes. An invented processor calculated the function with your number. The program itself never ran.',
  },
  {
    title: 'Follow an import',
    text: 'After a right answer, the program leaves a trace on the computer. Which import can do that? Open the imports, choose it, and go to the place that uses it.',
    hint: 'Windows and its programs keep their settings in the registry. Look for a name that starts with Reg.',
    where: [{ page: 'imports', at: [at(PLACES.registryImport), '.details li button'] }],
    done: { kind: 'open', start: PLACES.remember },
    found: 'RegSetKeyValueW writes into the registry. Malware uses such functions too, for example to start again each time you sign in. So always look at what is written, and where.',
  },
  {
    title: 'Read the arguments',
    text: 'The arguments of this call say what is written. What is the name of the value?',
    hint: 'Show the function as Rust. The second argument is the path, the third one is the name.',
    where: [{ page: 'code', at: [CODE] }],
    done: { kind: 'answer', answers: ['solved'] },
    found: 'The value "Solved" gets the number 1, in a place of its own. So the program only remembers that you won. The arguments told you that, not the name of the function.',
  },
  {
    title: 'Who is watching?',
    text: 'One import lets the program find out whether somebody studies it while it runs. What is its name?',
    hint: 'The tool for this is called a debugger. The name begins with "Is".',
    where: [{ page: 'imports', at: ['.row-list .filter input'] }],
    done: { kind: 'answer', answers: ['isdebuggerpresent', 'isdebuggerpresent()'] },
    found: 'Here the program only greets. Malware can do something harmless as long as it is watched. Reading shows you both ways, because nothing runs.',
  },
  {
    title: 'Find what is hidden',
    text: 'After the trace, the program shows one more text, but this one is not in the list of texts. Go back to the first function, called start, and open the function that gives back this text.',
    hint: 'Below "That is right." there are three more calls. The second one has a result, and the last one shows it.',
    where: [{ page: 'code', at: [`.functions ${at(PLACES.start)}`, `.details ${at(PLACES.uncover)}`] }],
    done: { kind: 'open', start: PLACES.uncover },
    found: 'A loop changes each byte with ^ 0xa5, and the result is readable. This is the simplest way to hide a text. The key stands in the code, because the program needs it too.',
  },
  {
    title: 'Let it solve itself',
    text: 'You do not have to calculate this by hand. Let the emulator run the function. Which secret word does the result show?',
    hint: 'Press Calculate, Start and Run. It needs no arguments. The text stands beside the result.',
    where: [
      { page: 'emulator', at: ['.emulator form button', '[data-move="run"]', '.state.end'] },
      { page: 'code', at: ['[data-tour="calculate"]'] },
    ],
    done: { kind: 'answer', answers: ['mimir'] },
    found: 'Malware hides its web addresses in the same way, and you can make them readable without running it. By the way: in the old stories, Odin gave one eye for a drink from the well of Mimir, and then understood the world.',
  },
  {
    title: 'Write it down',
    text: 'Give this function a name that says what it does, for example show_secret.',
    hint: 'Go back to the code and press the N key, or Rename at the right.',
    where: [{ page: 'code', at: ['[data-tour="rename"]'] }],
    done: { kind: 'named', start: PLACES.uncover },
    found: 'Look at start once more: the call has your name now. Each name makes the rest easier to read.',
  },
  {
    title: 'Your report',
    text: 'Somebody asks you whether this program is harmful. What is the best answer?',
    hint: 'A good answer says what the program does and how you know it.',
    where: [],
    done: { kind: 'choice', right: 1, options: [
      'It has no signs, so it is harmless.',
      'It asks for a number, writes one value into the registry and hides one text. It has no functions for the internet or for starting other programs.',
      'It hides a text and looks for a debugger, so it is malware.',
    ] },
    found: 'That is a good report. You did what people do with real malware: look, follow, read, prove, write down. Now read the lessons, or open a program of your own.',
  },
];

/** Whether a task without an answer is done. */
export function isDone(done: Done, now: Situation): boolean {
  switch (done.kind) {
    case 'open': return now.page === 'code' && now.start === done.start;
    case 'style': return now.page === 'code' && now.style === done.style;
    case 'result': return now.result?.start === done.start && now.result.value === done.value;
    case 'named': return now.name !== undefined && !now.name.startsWith('sub_');
    case 'answer': case 'choice': return false;
  }
}

/** Capitals, spaces and quotation marks do not count. */
export const isRightAnswer = (answers: string[], given: string) => (
  answers.includes(given.trim().replace(/^["']|["'.]$/g, '').toLowerCase())
);

/** The places on the page to look at, from general to exact. */
export function whereToLook({ where }: Task, page: PageName): string[] {
  if (where.length === 0) return [];
  const here = where.find((place) => place.page === page);
  // The last one is where such a task begins.
  return here ? here.at : [`[data-page="${where.at(-1)!.page}"]`];
}

const KEY = 'practice';
export type PracticeProgress = { task: number; isSolved: boolean; isOpen: boolean };

/** Reads what was stored. Anything that is damaged means a new start. */
export function parsePractice(stored: string | null): PracticeProgress {
  let found: Partial<Record<keyof PracticeProgress, unknown>> = {};
  try { found = (JSON.parse(stored ?? '{}') ?? {}) as typeof found; } catch { /* start again */ }
  const task = Number.isInteger(found.task) && TASKS[found.task as number] ? found.task as number : 0;
  return { task, isSolved: found.isSolved === true, isOpen: found.isOpen === true };
}
export const readPractice = () => parsePractice(localStorage.getItem(KEY));
export const storePractice = (progress: PracticeProgress) => localStorage.setItem(KEY, JSON.stringify(progress));
