/**
 * The tutorial: tasks with a small program that was written for it (`app/practice/practice.rs`).
 * Each task says what to find, leads there step by step, and the app knows when it is done. How it
 * looks is decided in `PracticePanel` and `TutorialPage`.
 */
import type { CodeStyle, PageName } from '../state/workspace.ts';

/** The app shows this instead of a folder, because the program is inside of the app. */
export const PRACTICE = 'practice.exe';

/** Counted from the image base. A test of the Rust part checks that they still fit the program. */
export const PLACES = {
  start: 0x1134,
  isRight: 0x10e8,
  compare: 0x10f3,
  remember: 0x10f4,
  write: 0x1129,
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
  | { kind: 'style'; start: number; style: CodeStyle }
  /** The first answer is the one that the app shows. */
  | { kind: 'answer'; answers: string[] }
  | { kind: 'choice'; options: string[]; right: number }
  | { kind: 'result'; start: number; value: string }
  | { kind: 'named'; start: number };

/**
 * One thing to do. Both places are CSS. `at` is what the app points to. The step is next as soon as
 * `needs` is on the page, or `at` if nothing else is said.
 */
export type Step = { text: string; at: string; needs?: string };

export type Task = { title: string; text: string; steps: Step[]; done: Done; found: string };
export type Chapter = { title: string; tasks: Task[] };

const menu = (page: PageName) => `[data-page="${page}"]`;
const row = (address: number) => `[data-address="${address}"]`;
const inCode = (start: number) => `.code-page [data-start="${start}"]`;
const inEmulator = (start: number) => `.emulator [data-start="${start}"]`;
const RUST = '[data-style="rust"]';
const isRust = (start: number) => `${inCode(start)} ${RUST}[aria-pressed="true"]`;

const openCode: Step = { text: 'Press Code at the left.', at: menu('code') };
const openFunction = (text: string, start: number): Step[] => [
  openCode,
  { text, at: `.functions ${row(start)}`, needs: '.code-page' },
];
const OPEN_START = 'In the list of functions, choose start.';
const showRust = (start: number): Step => ({ text: 'Press Rust above the code.', at: RUST, needs: inCode(start) });
const calculate = (start: number): Step => ({ text: 'Press Calculate at the right.', at: '[data-tour="calculate"]', needs: inCode(start) });
const run = (start: number): Step => ({ text: 'Press Run.', at: '[data-move="run"]', needs: `${inEmulator(start)} [data-move="run"]:not(:disabled)` });

export const CHAPTERS: Chapter[] = [
  {
    title: 'Look around',
    tasks: [
      {
        title: 'The first look',
        text: 'A program takes functions from libraries. They say what it is able to do. How many libraries does this one use?',
        steps: [
          { text: 'Press Overview at the left.', at: menu('overview') },
          { text: 'Look at the last of the four boxes at the top.', at: '.stats > :last-child' },
        ],
        done: { kind: 'answer', answers: ['2'] },
        found: 'Two libraries and only six functions: this program cannot do much. The signs below show nothing unusual. That does not mean that it is harmless, so you look for yourself.',
      },
      {
        title: 'Follow a text',
        text: 'Programs talk to their users. This one says "Wrong number" when you lose. Where the text is used, there is the important code.',
        steps: [
          { text: 'Press Texts at the left.', at: menu('texts') },
          { text: 'Choose the text "Wrong number. Try again."', at: row(PLACES.wrongText), needs: '.list-page' },
          { text: 'At the right, below "Used by", press the place that uses it.', at: '.details li button', needs: `${row(PLACES.wrongText)}[aria-current="true"]` },
        ],
        done: { kind: 'open', start: PLACES.start },
        found: 'You stand in the function that shows this message. One text was enough to find the important place. This works in nearly every program.',
      },
    ],
  },
  {
    title: 'Read the code',
    tasks: [
      {
        title: 'Read it as Rust',
        text: 'Machine code is hard to read. The app can write the same function as simple Rust code.',
        steps: [...openFunction(OPEN_START, PLACES.start), showRust(PLACES.start)],
        done: { kind: 'style', start: PLACES.start, style: 'rust' },
        found: 'Read only the calls first, from the top to the bottom. A question is shown, something is read, something is checked, and then there are two ways: right or wrong. Now you know the plan of the program.',
      },
      {
        title: 'Find the decision',
        text: 'The "if" above "That is right." looks at the result of one function. That function decides whether the number is right.',
        steps: [
          ...openFunction(OPEN_START, PLACES.start),
          { text: 'Double-click the line that calls sub_1400010e8. It opens that function.', at: `${inCode(PLACES.start)} [data-target="${PLACES.isRight}"]`, needs: inCode(PLACES.start) },
        ],
        done: { kind: 'open', start: PLACES.isRight },
        found: 'The function gets one value, compares it and gives back yes or no. Such a check is often very small, but everything depends on it.',
      },
      {
        title: 'Read the secret',
        text: 'This function compares your number with a fixed one. Which number does it accept?',
        steps: [
          ...openFunction('In the list of functions, choose sub_1400010e8.', PLACES.isRight),
          showRust(PLACES.isRight),
          { text: 'Look at the number behind ==. Write it below exactly as it is there, with 0x.', at: `[data-line="${PLACES.compare}"]`, needs: isRust(PLACES.isRight) },
        ],
        done: { kind: 'answer', answers: ['0x520', '1312', '520h', '520'] },
        found: 'You did not guess the number, you read it. 0x means that it is written in the hexadecimal way: 0x520 is 1312. That is why a program must never keep a password like this.',
      },
      {
        title: 'Prove it',
        text: 'Do not believe it yet, try it. The emulator can calculate this function with your number. The result must be 1, which means yes.',
        steps: [
          ...openFunction('In the list of functions, choose sub_1400010e8.', PLACES.isRight),
          calculate(PLACES.isRight),
          { text: 'Write the number, 0x520, as argument 1 and press Start.', at: '.emulator .details form', needs: inEmulator(PLACES.isRight) },
          run(PLACES.isRight),
          { text: 'This was another number. Change argument 1 and press Start again.', at: '.emulator .details form', needs: `${inEmulator(PLACES.isRight)} .state.end` },
        ],
        done: { kind: 'result', start: PLACES.isRight, value: '1' },
        found: '1 means yes. An invented processor calculated the function with your number. The program itself never ran.',
      },
    ],
  },
  {
    title: 'Find its traces',
    tasks: [
      {
        title: 'Follow an import',
        text: 'After a right answer, the program leaves a trace on the computer. Imports are the functions that it asks Windows for, and one of them writes into the registry, where Windows keeps its settings.',
        steps: [
          { text: 'Press Imports at the left.', at: menu('imports') },
          { text: 'Choose RegSetKeyValueW.', at: row(PLACES.registryImport), needs: '.list-page' },
          { text: 'At the right, below "Used by", press the place that uses it.', at: '.details li button', needs: `${row(PLACES.registryImport)}[aria-current="true"]` },
        ],
        done: { kind: 'open', start: PLACES.remember },
        found: 'RegSetKeyValueW writes into the registry. Malware uses such functions too, for example to start again each time you sign in. So always look at what is written, and where.',
      },
      {
        title: 'Read the arguments',
        text: 'The arguments in the brackets of this call say what is written. What is the name of the value?',
        steps: [
          ...openFunction('In the list of functions, choose sub_1400010f4.', PLACES.remember),
          showRust(PLACES.remember),
          { text: 'Look at the call of RegSetKeyValueW. First comes the main key, then the path, and then the name.', at: `[data-line="${PLACES.write}"]`, needs: isRust(PLACES.remember) },
        ],
        done: { kind: 'answer', answers: ['Solved'] },
        found: 'The value "Solved" gets the number 1, in a place of its own. So the program only remembers that you won. The arguments told you that, not the name of the function.',
      },
      {
        title: 'Who is watching?',
        text: 'A debugger is a tool to study a program while it runs. One import lets this program find out whether somebody does that. Which one?',
        steps: [
          { text: 'Press Imports at the left.', at: menu('imports') },
          { text: 'Read the six names, and choose the answer below.', at: '.row-list .long-list', needs: '.list-page' },
        ],
        done: { kind: 'choice', options: ['GetStdHandle', 'IsDebuggerPresent', 'ExitProcess'], right: 1 },
        found: 'Here the program only greets. Malware can do something harmless as long as it is watched. Reading shows you both ways, because nothing runs.',
      },
    ],
  },
  {
    title: 'What is hidden',
    tasks: [
      {
        title: 'Find what is hidden',
        text: 'After a right answer the program shows one more text, but it is not in the list of texts. So a function must make it while the program runs.',
        steps: [
          ...openFunction(OPEN_START, PLACES.start),
          { text: 'Double-click the line that calls sub_1400010c2. Its result is what is shown last.', at: `${inCode(PLACES.start)} [data-target="${PLACES.uncover}"]`, needs: inCode(PLACES.start) },
        ],
        done: { kind: 'open', start: PLACES.uncover },
        found: 'A loop changes each byte with ^ 0xa5, and the result is readable. This is the simplest way to hide a text. The key stands in the code, because the program needs it too.',
      },
      {
        title: 'Let it solve itself',
        text: 'You do not have to calculate this by hand. Let the emulator run the function. Which secret word does the result show?',
        steps: [
          ...openFunction('In the list of functions, choose sub_1400010c2.', PLACES.uncover),
          calculate(PLACES.uncover),
          { text: 'Press Start. This function needs no arguments.', at: '.emulator .details form button', needs: inEmulator(PLACES.uncover) },
          run(PLACES.uncover),
          { text: 'Read the text beside the result. The secret word is in it.', at: '.state.end', needs: `${inEmulator(PLACES.uncover)} .state.end` },
        ],
        done: { kind: 'answer', answers: ['MIMIR'] },
        found: 'Malware hides its web addresses in the same way, and you can make them readable without running it. By the way: in the old stories, Odin gave one eye for a drink from the well of Mimir, and then understood the world.',
      },
      {
        title: 'Write it down',
        text: 'You know now what this function does. Give it a name that says it, so that you never have to find it out again.',
        steps: [
          ...openFunction('In the list of functions, choose sub_1400010c2.', PLACES.uncover),
          { text: 'Press Rename at the right, and write for example show_secret.', at: '[data-tour="rename"]', needs: inCode(PLACES.uncover) },
        ],
        done: { kind: 'named', start: PLACES.uncover },
        found: 'Look at start once more: the call has your name now. Each name makes the rest easier to read.',
      },
      {
        title: 'Your report',
        text: 'Somebody asks you whether this program is harmful. A good answer says what it does and how you know it. Which one is the best?',
        steps: [],
        done: { kind: 'choice', right: 1, options: [
          'It has no signs, so it is harmless.',
          'It asks for a number, writes one value into the registry and hides one text. It has no functions for the internet or for starting other programs.',
          'It hides a text and looks for a debugger, so it is malware.',
        ] },
        found: 'That is a good report. You did what people do with real malware: look, follow, read, prove, write down. Now read the lessons, or open a program of your own.',
      },
    ],
  },
];

/** All tasks in their order. What is stored counts them from here, so new ones belong at the end. */
export const TASKS = CHAPTERS.flatMap(({ tasks }) => tasks);
export const chapterOf = (task: number) => CHAPTERS.find(({ tasks }) => tasks.includes(TASKS[task]!))!;

/** Whether a task without an answer is done. */
export function isDone(done: Done, now: Situation): boolean {
  switch (done.kind) {
    case 'open': return now.page === 'code' && now.start === done.start;
    case 'style': return now.page === 'code' && now.start === done.start && now.style === done.style;
    case 'result': return now.result?.start === done.start && now.result.value === done.value;
    case 'named': return now.name !== undefined && !now.name.startsWith('sub_');
    case 'answer': case 'choice': return false;
  }
}

/** Capitals, spaces and quotation marks do not count. */
export function isRightAnswer(answers: string[], given: string): boolean {
  const plain = given.trim().replace(/^["']|["'.]$/g, '').toLowerCase();
  return answers.some((answer) => answer.toLowerCase() === plain);
}

/** What the app shows to a user who gives up. The other tasks are done by following the steps. */
export function answerOf(done: Done): string | undefined {
  if (done.kind === 'answer') return done.answers[0];
  return done.kind === 'choice' ? done.options[done.right] : undefined;
}

/**
 * The step to do now: the last one whose place is on the page. So it goes back by itself when the
 * user opens another page. `has` says whether something is on the page.
 */
export const currentStep = (steps: Step[], has: (place: string) => boolean) => (
  Math.max(0, steps.findLastIndex(({ at, needs }) => has(needs ?? at)))
);

const KEY = 'practice';
export type PracticeProgress = {
  task: number;
  /** Whether the task is done that is shown. */
  isSolved: boolean;
  isOpen: boolean;
  /** All tasks that were done. */
  solved: number[];
  /** Whether the app points to the place of each step. */
  isGuided: boolean;
};

/** Reads what was stored. Anything that is damaged means a new start. */
export function parsePractice(stored: string | null): PracticeProgress {
  let found: Partial<Record<keyof PracticeProgress, unknown>> = {};
  try { found = (JSON.parse(stored ?? '{}') ?? {}) as typeof found; } catch { /* start again */ }
  const isTask = (task: unknown): task is number => Number.isInteger(task) && !!TASKS[task as number];
  const task = isTask(found.task) ? found.task : 0;
  const isSolved = found.isSolved === true;
  // Up to version 3.0 only the place was stored, and the tasks came one after the other.
  const solved = Array.isArray(found.solved)
    ? [...new Set(found.solved.filter(isTask))]
    : TASKS.map((_, number) => number).filter((number) => number < task || (number === task && isSolved));
  return { task, isSolved, isOpen: found.isOpen === true, solved, isGuided: found.isGuided !== false };
}
export const readPractice = () => parsePractice(localStorage.getItem(KEY));
export const storePractice = (progress: PracticeProgress) => localStorage.setItem(KEY, JSON.stringify(progress));
