/** The lessons of the guide. Only text and data: how they look is decided in `GuidePage`. */
import type { CodeStyle, PageName } from '../state/workspace.ts';

/** A button that brings the reader to the place that a lesson is about. */
export type Try = { title: string; page: Exclude<PageName, 'guide'>; style?: CodeStyle; go?: 'start' };

export type Part =
  | { kind: 'text'; text: string }
  | { kind: 'list'; items: string[] }
  | { kind: 'code'; text: string }
  | { kind: 'table'; rows: [string, string][] }
  /** A picture from `public/guide`. The numbers in it belong to the points. */
  | { kind: 'image'; name: string; size: [width: number, height: number]; alt: string; points: string[] }
  | { kind: 'warning'; text: string }
  | { kind: 'try'; text: string; to: Try[] }
  | { kind: 'question'; question: string; answer: string };

export type Lesson = { id: string; title: string; goal: string; parts: Part[] };

/** The program for all examples. Every Windows computer has it, and it is harmless. */
export const EXAMPLE = 'C:\\Windows\\System32\\notepad.exe';

/** The list of lessons in parts, in the same order. */
export const GROUPS: { title: string; lessons: string[] }[] = [
  { title: 'Begin', lessons: ['start', 'app', 'look', 'signs'] },
  { title: 'Find the place', lessons: ['where', 'traces'] },
  { title: 'Read the code', lessons: ['machine', 'calls', 'graph', 'rust', 'notes', 'search'] },
  { title: 'Try it out', lessons: ['emulator', 'compare', 'debugger'] },
  { title: 'On your own', lessons: ['exercise', 'malware'] },
];

export const LESSONS: Lesson[] = [
  {
    id: 'start',
    title: 'What reverse engineering is',
    goal: 'Know what you do here, and how to do it safely.',
    parts: [
      { kind: 'text', text: 'Programmers write source code. A compiler turns it into machine code: numbers that the processor understands. Names, comments and types are mostly lost on the way. Reverse engineering goes back: you look at the machine code and find out what the program does.' },
      { kind: 'text', text: 'People do this to study malware, to find security problems, to repair old programs without source code, and to learn how computers work.' },
      { kind: 'list', items: [
        'You look for answers to questions. "Does this program send data?" is a good one. "What does everything do?" is not: even small programs have hundreds of functions.',
        'You start with a guess, look for proof, and write down what you found. Then you take the next guess.',
        'Odin Eye only reads the file. It runs a program only in the debugger, and only after asking you.',
      ] },
      { kind: 'warning', text: 'Study only programs that you may study. Your own programs, malware for your protection and exercises made for this are fine. For other programs, the licence and the law of your country decide.' },
      { kind: 'try', text: 'The pictures in the lessons show notepad from Windows. It is harmless, and you know already what it does. Open it with the button at the top of this page. On a Mac or Linux, copy it from a Windows computer, or try the same steps with the practice program. Addresses can differ from the pictures.', to: [] },
    ],
  },
  {
    id: 'app',
    title: 'Find your way in this app',
    goal: 'Know what each page is for, and how to move between them.',
    parts: [
      { kind: 'image', name: 'app', size: [1360, 860], alt: 'The window with a file open', points: [
        'The menu. Each page shows the same file in another way. Press More for those that you need less often.',
        'Back and forward, as in a web browser. You can always return to where you were.',
        'Go to an address or a name, from every page.',
        'Open another file. You can also drop one on the window.',
        'The language of the app.',
      ] },
      { kind: 'table', rows: [
        ['Home', 'Open a file, or one of your recent files.'],
        ['Overview', 'What the file is, and what is unusual about it. Start here.'],
        ['Texts', 'Messages, file names and web addresses in the file.'],
        ['Imports', 'The functions that the program uses from the system and other libraries.'],
        ['Exports', 'The functions that it offers to other programs. The menu only has it if there are some, mostly in .dll files.'],
        ['Code', 'All functions. Choose one to see what it does, as a list, a graph or Rust.'],
        ['Emulator', 'Calculates a function with real values, step by step.'],
        ['Debugger', 'Really runs the program and stops it where you want. It asks you first.'],
        ['Search', 'Finds bytes, texts and numbers in the whole file.'],
        ['Bytes', 'The file as it is. You need it for places that are not code.'],
        ['Compare', 'Shows what is different in an older version.'],
      ] },
      { kind: 'text', text: 'In a list, type in the filter to see fewer rows, and press the title of a column to sort. Press a row to see who uses it. In the code, a double click on a call opens the function that is called.' },
      { kind: 'text', text: 'Grey names belong to the C and C++ libraries that the compiler adds. The box above the list hides them, so that only the code of the author is left.' },
      { kind: 'text', text: 'A right click on a line or a row shows what can be done with it: give a name, copy, or open it in the emulator. Pull the gap between two panels to make one of them wider. F1 shows all keys.' },
      { kind: 'table', rows: [
        ['Ctrl+O', 'Open a file'],
        ['Ctrl+G', 'Go to an address or name'],
        ['Enter', 'Follow the selected line'],
        ['Alt+Left, Alt+Right', 'Back and forward'],
        ['Space', 'Switch between list, graph and Rust'],
        ['N', 'Give the function a name'],
        ['V', 'Give a variable, a structure or a field in the Rust view a name'],
        [';', 'Write a comment'],
      ] },
      { kind: 'try', text: 'Open the code, choose any function in the list, and double-click a call in it. Then go back with Alt+Left.', to: [{ title: 'Open the code', page: 'code', go: 'start' }] },
      { kind: 'question', question: 'Can you break the file with this app?', answer: 'No. The file is only read. Your names and comments are stored in another place.' },
    ],
  },
  {
    id: 'look',
    title: 'The first look',
    goal: 'Get an impression of a file in one minute.',
    parts: [
      { kind: 'text', text: 'The Overview answers the first questions: What kind of file is it? What is unusual? A program is divided into sections, and each one has a purpose:' },
      { kind: 'table', rows: [
        ['.text', 'The machine code. It may be read and run, but not changed.'],
        ['.rdata', 'Fixed data, such as texts and the lists of imports and exports.'],
        ['.data', 'Data that changes while the program runs.'],
        ['.rsrc', 'Pictures, menus and dialogs.'],
      ] },
      { kind: 'text', text: 'Programs for Linux have such parts too, with other names: fixed data is in .rodata, and .plt and .got lead to the functions of libraries.' },
      { kind: 'image', name: 'overview', size: [1164, 786], alt: 'The overview of notepad', points: [
        'What kind of program it is, and how big.',
        'The SHA-256: the fingerprint of this file.',
        'The signs: what is worth a closer look, and why.',
      ] },
      { kind: 'text', text: 'Randomness goes from 0 to 8. Normal code is around 6. Close to 8 means that the content is packed or encrypted. Then you only see the small part that unpacks the rest. This is common in malware, but some honest programs do it too.' },
      { kind: 'text', text: 'A program does not begin with the code of its author: the compiler adds some before it. If the app finds the right place, "Show main" leads you there.' },
      { kind: 'try', text: 'Look at the table of sections of notepad. Which section may be run, and how random is it?', to: [{ title: 'Open the overview', page: 'overview' }] },
    ],
  },
  {
    id: 'signs',
    title: 'What the signs mean',
    goal: 'Judge a sign without fear, and know what to do next.',
    parts: [
      { kind: 'text', text: 'The overview lists signs: things in the file that can matter. Most of them come from the imports, because a program needs certain functions of the system for certain things. A sign says what the program could do, not what it does, and never that it is harmful.' },
      { kind: 'image', name: 'signs', size: [1164, 470], alt: 'The signs of notepad', points: [
        'How much attention it needs.',
        'What the program could do, and why that matters.',
        'The proof: the functions or sections that were found.',
      ] },
      { kind: 'table', rows: [
        ['Warning', 'Rare in normal programs. Find out why it is there before you run the file.'],
        ['Look closer', 'Often harmless, but also used by malware. Look at the code that uses it.'],
        ['Good to know', 'Very common. It tells you what the program can do.'],
      ] },
      { kind: 'text', text: 'These are the ones that you see most often:' },
      { kind: 'table', rows: [
        ['Looks for a debugger', 'Some programs hide when they are studied. Many others only want to know whether their programmer is testing them.'],
        ['Writes messages for a debugger', 'The programmer left test messages in it. They can even help you: look for them in the texts.'],
        ['Uses the network', 'It can send and receive data. Normal for a browser, strange for a calculator.'],
        ['Looks for functions while it runs', 'It asks for functions by name with GetProcAddress, so the imports may not show everything. Very common.'],
        ['Can put code into other programs', 'Debuggers need this. For most other programs it is a bad sign.'],
        ['The code looks packed or encrypted', 'You see only the part that unpacks the rest.'],
      ] },
      { kind: 'text', text: 'The app knows the names of common packers, such as UPX, and names them. The code is then not the real one: do not waste time on it. Look at the texts, the imports and the data behind the program, or get the unpacked file first.' },
      { kind: 'text', text: 'What to do with a sign: copy the name of the function, look for it in the imports, and press it. "Used by" shows the places in the code. Go there and find out what it is used for.' },
      { kind: 'text', text: 'Always ask: does this fit the program? One sign means little. Several signs that do not fit the purpose of the program mean more. And a file without any sign can still be harmful.' },
      { kind: 'try', text: 'Look at the signs of notepad and think of an honest reason for each of them. Then look for OutputDebugStringW in the imports and see who uses it.', to: [{ title: 'Open the overview', page: 'overview' }, { title: 'Open the imports', page: 'imports' }] },
      { kind: 'question', question: 'A file has a section that may be changed and also run. Why is this suspicious?', answer: 'The program can write new code there and then run it. Packed programs work like this: the real code only appears in memory. Normal compilers keep code and changing data apart.' },
    ],
  },
  {
    id: 'where',
    title: 'Where do I look?',
    goal: 'Get from your question to the right page.',
    parts: [
      { kind: 'text', text: 'The hardest part at the beginning is to know where to start. Begin with a question, and look it up here:' },
      { kind: 'table', rows: [
        ['Does it use the internet?', 'Overview: the sign "Uses the network". Then Texts: type http or www in the filter. The place that uses the address shows what is sent.'],
        ['Which files does it use?', 'Texts: type a dot and an ending, such as .txt or .dat. Or Imports: CreateFileW on Windows, open and fopen on Linux. Their first argument is the name of the file.'],
        ['Does it start by itself?', 'Texts: type Run or cron. Imports: RegSetValueExW and CreateServiceW. Look at what is written there.'],
        ['Where is the password checked?', 'Texts: the message that appears if it is wrong. Go to the place that uses it, and read the "if" above it.'],
        ['Does it hide something?', 'Overview: signs, and a randomness close to 8. Code: loops that change each byte with ^. Let the emulator run such a function.'],
        ['What does this function do?', 'Code, as Rust. Read the calls first, then the conditions around them. Prove your guess in the emulator.'],
        ['Who calls this function?', 'Code: the list at the right. Go up until you know a text or an import.'],
        ['What is new in this version?', 'Compare, with the older file.'],
      ] },
      { kind: 'text', text: 'You find nothing? Then the texts can be hidden, or the program looks up its functions while it runs. Look for who uses GetProcAddress or dlsym, and for loops that change bytes.' },
      { kind: 'try', text: 'Take one question from the table and answer it for the open program.', to: [{ title: 'Open the texts', page: 'texts' }, { title: 'Open the imports', page: 'imports' }] },
      { kind: 'question', question: 'A program shows "Your trial is over". Where do you look to find out how it knows that?', answer: 'In the texts. The place that uses this message is behind a condition, and above it the program compares a date or a number. Look at where this value comes from: a file, the registry or a server.' },
    ],
  },
  {
    id: 'traces',
    title: 'Follow texts and imports',
    goal: 'Find the interesting function without reading all of them.',
    parts: [
      { kind: 'text', text: 'Never start to read at the top. Start with something that you understand, and go from there to the code that uses it.' },
      { kind: 'list', items: [
        'Texts are error messages, file names, web addresses. A message like "Wrong password" leads you directly to the function that checks the password.',
        'Imports are functions that the program asks the system for. A program can do hardly anything without them. To write a file it needs WriteFile on Windows, and write or fwrite on Linux. To use the internet it needs functions from ws2_32.dll or winhttp.dll on Windows, and socket and connect on Linux.',
      ] },
      { kind: 'text', text: 'Choose a text or an import. At the right you see "Used by": every place in the code that refers to it. Press one of them, and you stand in the function that you looked for.' },
      { kind: 'image', name: 'imports', size: [1164, 430], alt: 'The list of imports, filtered', points: [
        'Type a part of the name to filter the list.',
        'Choose the function.',
        'These places in the code use it. Press one to go there.',
      ] },
      { kind: 'try', text: 'Type GetLocalTime in the filter of the imports. It asks Windows for the current time. Who uses it?', to: [{ title: 'Open the imports', page: 'imports' }, { title: 'Open the texts', page: 'texts' }] },
      { kind: 'question', question: 'Two functions with the same name exist: CreateFileA and CreateFileW. What is the difference?', answer: 'Functions with A at the end take texts with one byte for each letter, those with W take texts with two bytes. Windows itself uses the second kind, so you often see W.' },
    ],
  },
  {
    id: 'machine',
    title: 'Read machine code',
    goal: 'Understand the ten instructions that make up most of the code.',
    parts: [
      { kind: 'text', text: 'The processor calculates with registers: a few small boxes with a number in each. In 64-bit programs they are called rax, rbx, rcx, rdx, rsi, rdi, rbp, rsp and r8 to r15. eax is the lower half of rax, ax the lowest two bytes and al the lowest one.' },
      { kind: 'text', text: 'An instruction is written as: name, target, source. Square brackets mean "the memory at this address".' },
      { kind: 'table', rows: [
        ['mov eax, 5', 'Put 5 into eax.'],
        ['mov eax, [rcx+8]', 'Read the number that stands 8 bytes after the address in rcx.'],
        ['lea rax, [rcx+8]', 'Only calculate the address. Nothing is read.'],
        ['add, sub, imul', 'Calculate. The result goes into the target.'],
        ['xor eax, eax', 'Set eax to 0. This is a short way to do it.'],
        ['cmp eax, 5', 'Compare. Only the next jump looks at the result.'],
        ['test eax, eax', 'Is eax zero?'],
        ['je, jne, jg, jb …', 'Jump if equal, not equal, greater, below …'],
        ['call', 'Run another function, then come back.'],
        ['ret', 'Go back to the function that called.'],
      ] },
      { kind: 'text', text: 'Numbers with 0x are hexadecimal: 0x10 is 16, and 0xff is 255.' },
      { kind: 'image', name: 'list', size: [1110, 640], alt: 'The machine code of a function as a list', points: [
        'The address of each instruction. Above it, you can show its bytes too.',
        'The instruction itself.',
        'The name of the function that is called. Press it to go there.',
        'All places that use what you selected.',
      ] },
      { kind: 'try', text: 'Look at the first function that runs. Move with the arrow keys. Press Enter on a call to follow it, and Alt with the left arrow to come back.', to: [{ title: 'Open the start of the program', page: 'code', style: 'list', go: 'start' }] },
      { kind: 'question', question: 'What do these two lines do?  xor ecx, ecx  and then  call ExitProcess', answer: 'They end the program with the number 0. ecx holds the first argument of a call, as the next lesson shows, and 0 usually means that all went well.' },
    ],
  },
  {
    id: 'calls',
    title: 'Functions and their arguments',
    goal: 'See what a function gets and what it gives back.',
    parts: [
      { kind: 'text', text: 'When a program calls a function, it follows the rules of its system. In 64-bit programs for Windows they are:' },
      { kind: 'table', rows: [
        ['rcx, rdx, r8, r9', 'The first four arguments, in this order.'],
        ['the stack', 'All further arguments.'],
        ['rax', 'The result.'],
        ['rbx, rsi, rdi, rbp, r12 to r15', 'The called function must leave them as they were. So values that are needed later are kept here.'],
      ] },
      { kind: 'text', text: 'Programs for Linux have other rules: the first six arguments are in rdi, rsi, rdx, rcx, r8 and r9, and only rbx, rbp and r12 to r15 must stay as they were.' },
      { kind: 'text', text: 'Programs for ARM processors have other names for all this. The registers are x0 to x30, and w0 is the lower half of x0. The first eight arguments are in x0 to x7, and the result is in x0. ldr reads from memory, str writes to it, bl calls a function and ret goes back. The Rust view looks nearly the same for all processors.' },
      { kind: 'text', text: 'In 32-bit programs, all arguments are usually on the stack, and "push" puts them there. The last one goes first.' },
      { kind: 'text', text: 'The stack is memory for the variables of a function. rsp shows where it ends. That is why a function starts with "sub rsp, …": it makes space.' },
      { kind: 'text', text: 'If a call goes to a function of the system, look for its name: on learn.microsoft.com for Windows, on man7.org for Linux. There you find what each argument means. This is the best source that you have, because it is correct.' },
      { kind: 'code', text: 'mov  r9d, 4\nxor  r8d, r8d\ncall RegSetValueExW' },
      { kind: 'question', question: 'These lines set the third and fourth argument of RegSetValueExW. Look the function up: what does the 4 mean?', answer: 'The fourth argument is the type of the value. 4 is REG_DWORD, a number with 4 bytes. So the program stores a number in the registry.' },
    ],
  },
  {
    id: 'graph',
    title: 'Decisions and loops',
    goal: 'See the shape of a function before you read it.',
    parts: [
      { kind: 'text', text: 'The graph shows a function as blocks. The lines in a block always run one after the other. The arrows show where it can go on:' },
      { kind: 'list', items: [
        'Green: the condition of the jump is true. Red: it is false.',
        'A dashed arrow goes back up. This is a loop.',
        'Many small blocks in a chain are often checks: each one can end the function with an error.',
      ] },
      { kind: 'image', name: 'graph', size: [1110, 780], alt: 'The same function as a graph', points: [
        'Choose the graph here, or press the space key.',
        'A block. It ends where the code can go two ways.',
        'Follow the arrows: green if the condition is true, red if not.',
      ] },
      { kind: 'text', text: 'Look at the shape first. Where are the loops? Which way leads quickly to the end? Often you only need to read a few blocks.' },
      { kind: 'try', text: 'Look at a function as a graph. The space key switches between list, graph and Rust. Hold Ctrl and turn the wheel to change the size.', to: [{ title: 'Open the graph', page: 'code', style: 'graph', go: 'start' }] },
      { kind: 'question', question: 'A loop changes each byte of a long block of data with xor and the same small number. What could this be?', answer: 'A simple way to hide data. Malware often keeps its texts like this, so that they do not appear in the list of texts. The small number is the key.' },
    ],
  },
  {
    id: 'rust',
    title: 'Read it as Rust',
    goal: 'Understand a function faster, and know what the view cannot tell you.',
    parts: [
      { kind: 'text', text: 'The Rust view writes the function in a form that is easier to read. Odin Eye does this itself, with fixed rules. It puts calculations together, turns jumps into if and loop, and removes what nobody uses.' },
      { kind: 'code', text: 'if eax != 0 {\n    local_20 = ebx;\n}\nreturn RegSetValueExW(rcx, rdx, 0, 4, &arg_18, 4);' },
      { kind: 'image', name: 'rust', size: [1110, 640], alt: 'The same function as Rust', points: [
        'Choose Rust here.',
        'A call with its arguments. Compare it with the documentation of the function.',
        'A decision: the lines inside only run if the condition is true.',
        'What the chosen line does, in simple words.',
      ] },
      { kind: 'text', text: 'Press a line, or move with the arrow keys. At the right, "This line" says what it does and what its words mean.' },
      { kind: 'text', text: 'Press a variable to see it everywhere in the function. Press v to give it a name that you understand.' },
      { kind: 'text', text: 'Structures and their fields can have names too: press A or field_10, then v. Odin Eye follows the calls and shows the same names in the other functions that use the structure. If it is wrong in one of them, press the structure there with the right mouse button and choose that it is not this one.' },
      { kind: 'table', rows: [
        ['file, path …', 'Variables whose name comes from a known function that uses them.'],
        ['rax, rax_2 …', 'Variables without a better name. They are called like the register where they are. rax_2 is another value that is in rax later.'],
        ['local_20', 'A variable on the stack. arg_ is an argument that was given on the stack.'],
        ['fn name(rcx: &mut A) -> u32', 'The function gets the address of a structure and gives back a number of 4 bytes. If there is no ->, it gives back nothing, or it is not known what.'],
        ['struct A { … } // rcx', 'A structure: values that stand side by side in memory. Behind // are the variables that hold its address.'],
        ['rcx.field_10', 'The value 0x10 bytes behind the address in rcx, as a field of its structure.'],
        ['rcx[rdx]', 'One value in a list. The first one has the number 0.'],
        ['read::<u32>(rcx)', 'Read 4 bytes from memory, at an address about which nothing more is known.'],
        ['xmm0 * 2.5', 'A calculation with decimal numbers. They stand in the registers xmm0 to xmm15.'],
        ["break 'to_…", 'Leave the block with this name. The code goes on after it.'],
        ['f32x4(xmm0) + f32x4(xmm1)', 'The same bytes, seen as a group of four numbers. Each one is added on its own. Pictures, sound and encryption use this.'],
        ['asm!("…")', 'An instruction that the rules do not know. It is shown as it is.'],
      ] },
      { kind: 'warning', text: 'This is a help for reading, not the original source, and it cannot be compiled. Types and the arguments of calls are guesses. If something important depends on a line, select it and check it in the list.' },
      { kind: 'table', rows: [
        ['1. Rust', 'Start here. It is the fastest way to understand what a function does.'],
        ['2. Graph', 'For many decisions and loops. You see the shape of the function.'],
        ['3. List', 'To check. Only the list shows exactly what the processor does.'],
      ] },
      { kind: 'try', text: 'Switch between Rust and the list. The selected line stays the same, so you can compare them.', to: [{ title: 'Open the Rust view', page: 'code', style: 'rust', go: 'start' }] },
    ],
  },
  {
    id: 'notes',
    title: 'Names and comments',
    goal: 'Let each thing that you find make the next one easier.',
    parts: [
      { kind: 'text', text: 'This is the most important habit. A function called sub_1400082b0 says nothing. Once you know that it joins two texts, call it join_text, and every place that calls it becomes easier to read.' },
      { kind: 'list', items: [
        'Press n to name the open function.',
        'Press ; to write a comment at the selected line.',
        'Name small functions first. The big ones that use them then nearly explain themselves.',
        'If you are not sure, say so in the name: maybe_decrypt.',
      ] },
      { kind: 'image', name: 'name', size: [1110, 640], alt: 'A function gets a new name', points: [
        'Press n, or Rename at the right.',
        'Write what the function does, then save.',
      ] },
      { kind: 'text', text: 'Names and comments are kept on this computer and come back when you open the same file again. The file itself is not changed.' },
      { kind: 'try', text: 'Give the start function another name, and then take it back by leaving the name empty.', to: [{ title: 'Open the start of the program', page: 'code', go: 'start' }] },
    ],
  },
  {
    id: 'search',
    title: 'Search for bytes and numbers',
    goal: 'Find something that has no name.',
    parts: [
      { kind: 'text', text: 'Some traces are only numbers. The search looks through the whole file, for bytes, texts and numbers of each size. In a search for bytes, ?? stands for any byte.' },
      { kind: 'table', rows: [
        ['4D 5A', 'The start of a Windows program. If it appears a second time, another program may be hidden inside.'],
        ['7F 45 4C 46', 'The start of a Linux program.'],
        ['50 4B 03 04', 'The start of a ZIP file.'],
        ['63 7C 77 7B', 'The start of a table of the AES encryption. The program probably encrypts or decrypts something.'],
        ['0F 31', 'The instruction rdtsc, which reads a clock. Some malware uses it to notice that somebody watches it.'],
      ] },
      { kind: 'text', text: 'Short patterns also appear by chance. Two bytes prove nothing: look at the place where they were found.' },
      { kind: 'image', name: 'search', size: [1164, 430], alt: 'The search for bytes', points: [
        'What you search for: bytes, a text or a number.',
        'The pattern.',
        'Each place where it was found. Press it to go there.',
      ] },
      { kind: 'try', text: 'Search for the bytes 4D 5A in notepad, and look at what stands around each place.', to: [{ title: 'Open the search', page: 'search' }] },
      { kind: 'question', question: 'Numbers with several bytes stand in the file with the lowest byte first. How do you find the number 0x12345678 as bytes?', answer: 'Search for 78 56 34 12. Or choose the number with 4 bytes in the search, which does this for you.' },
    ],
  },
  {
    id: 'emulator',
    title: 'Calculate with real values',
    goal: 'Watch a function work, without running the program.',
    parts: [
      { kind: 'text', text: 'The emulator is an invented processor with invented memory. It calculates a function instruction by instruction and shows each value. The code does not run on your computer and reaches nothing outside, so this also works with malware.' },
      { kind: 'list', items: [
        'Open a function in Code and press Emulator.',
        'Write its arguments, if it needs some, and press Start.',
        'Press F7 for each step. At the right, values that have just changed are yellow.',
        'Went too far? F6 takes a step back.',
      ] },
      { kind: 'table', rows: [
        ['Asks you', 'The program calls the system. You say what the result is, for example 0 for a mistake, and see what the program does then.'],
        ['Stops in red', 'The real program would crash here. The text says why, for example because memory is used that was given back.'],
      ] },
      { kind: 'warning', text: 'A function that you start in the middle of a program does not know what happened before it. If it crashes at once, it probably only misses an argument or a value that another function sets.' },
      { kind: 'try', text: 'Start the first function of notepad in the emulator, press F7 a few times, and watch rsp when something is pushed.', to: [{ title: 'Open the start in the emulator', page: 'emulator', go: 'start' }] },
    ],
  },
  {
    id: 'compare',
    title: 'What did the update change?',
    goal: 'Find the few functions that are different in a new version.',
    parts: [
      { kind: 'text', text: 'A new version of a program has thousands of functions, but an update often changes only a few. Security teams look at exactly these: they show which mistake was corrected.' },
      { kind: 'list', items: [
        'Open the new version, then go to Compare and open the older one.',
        'Look at the changed functions. Those with the smallest percentage changed the most.',
        'Red lines are only in the older version, green ones only in the new one.',
        'Press the arrows to go from change to change.',
      ] },
      { kind: 'text', text: 'Functions have no names in most files, and all addresses change. The app finds partners by their code, their texts and who calls them. That is nearly always right, but not always: if two functions have nothing in common, they are probably no partners.' },
      { kind: 'text', text: 'Did you write names and comments in the older version? "Take over" brings them to the same places in the new one. What you wrote there already stays.' },
      { kind: 'question', question: 'In a new version, one function has a new "if" that compares a size before it copies memory. What does that tell you?', answer: 'The older version probably copied too much if the size was wrong. Such a mistake can be a security problem, and the update corrects it. Whoever still uses the older version should update.' },
      { kind: 'try', text: 'Keep a copy of a program of your own before you update it. Then compare both.', to: [{ title: 'Open Compare', page: 'compare' }] },
    ],
  },
  {
    id: 'debugger',
    title: 'When you need a debugger',
    goal: 'Know what a debugger adds, and stop a program where it gets interesting.',
    parts: [
      { kind: 'text', text: 'Reading shows what a program can do. A debugger runs the program and stops it where you want. Then you see the real values in the registers and in memory.' },
      { kind: 'text', text: 'The page Debugger does this for programs for Windows, on Windows. Find the interesting place by reading first. Then you only have to look at that one place while the program runs.' },
      { kind: 'warning', text: 'In a debugger, the program really runs. Do this with malware only in a virtual machine without network and without your files.' },
      { kind: 'image', name: 'address', size: [700, 560], alt: 'The address of an instruction', points: [
        'Choose the instruction where you want to stop. Its address stands at the left.',
        'The name of the function starts with the same address.',
      ] },
      { kind: 'text', text: 'Windows loads a program at another address each time. The code on this page always shows the addresses of the file, so you need not calculate. Only the values in registers and in memory are the real ones.' },
      { kind: 'table', rows: [
        ['Start', 'Loads the program. It stands still before its first instruction.'],
        ['F2', 'Set a breakpoint: the program stops here before it runs this instruction.'],
        ['F9', 'Run until the next breakpoint.'],
        ['F8', 'Run one instruction. A call counts as one.'],
        ['F7', 'The same, but go into the called function.'],
        ['F12', 'Pause a program that runs.'],
      ] },
      { kind: 'text', text: 'When it stops at a call, the box above the code shows the function and its arguments. Press F8, and rax holds the result.' },
      { kind: 'list', items: [
        'You do not know the place? Write the name of a function of the system into the field for breakpoints, for example CreateFileW. The program stops at each call, and the list of calls shows which of its functions wanted it.',
        'Press a register to change its value. So you can try what the program does in the other case.',
        'It stops at errors by itself, and says what happened.',
      ] },
      { kind: 'text', text: 'Where does the program keep a number that you see in its window? The part "Find a value" searches its memory, also while it runs:' },
      { kind: 'list', items: [
        'Search for the number that you see now. Often there are thousands of places with it.',
        'Let the program change the number, write the new one and press "Search again". Few places are left, often only one.',
        'You do not see a number, for example for a bar that gets shorter? Begin with "is not known yet". Then search for what got smaller or has not changed.',
        'Press the value to change it. The box beside it holds the value: the program can write there, but it is set back at once.',
      ] },
      { kind: 'text', text: 'Now the best part: which code changes this number? Press ⋯ beside the value and choose "Stop when the program writes here". At the next change the program stands still right behind the instruction that did it, and the list of calls shows how it came there.' },
      { kind: 'text', text: 'Does a breakpoint stop too often? Press "always" beside it and write when it should stop, for example rcx == 5. With hits >= 100 it stops at the hundredth time.' },
      { kind: 'text', text: 'The program runs already? Open its file, or choose it on the start page under "Choose a running program". On this page press "Join". With "Leave" it runs on as if nothing had happened.' },
      { kind: 'text', text: 'For programs for Linux, people use gdb. The steps are the same. Other debuggers for Windows, for example x64dbg, use the same keys.' },
      { kind: 'try', text: 'Notepad is harmless. Open it in the debugger, set a breakpoint at CreateFileW, press Run, and open a text file in its window.', to: [{ title: 'Open the debugger', page: 'debugger' }] },
      { kind: 'question', question: 'Why do you not start with the debugger?', answer: 'Even a small program runs millions of instructions, and malware can notice that it is watched. If you read first, you know where to stop and what you want to see there.' },
    ],
  },
  {
    id: 'exercise',
    title: 'Exercise: the date in notepad',
    goal: 'Use everything together and answer a real question.',
    parts: [
      { kind: 'text', text: 'When you press F5 in the classic notepad, it writes the time and date into the text. Question: which function does this, and how?' },
      { kind: 'list', items: [
        'To write the date, the program must first know the time. Which Windows function gives it? Look for it in the imports.',
        'Go to the places that use it. There may be more than one. What else does each of them call, and what does that tell you?',
        'Read this function in the Rust view, from the top to the bottom. Look only at the calls first.',
        'Give the function a name.',
      ] },
      { kind: 'try', text: 'Try it alone first, and only then open the answers. Your notepad may be another version, so addresses and details can differ.', to: [{ title: 'Open the imports', page: 'imports' }] },
      { kind: 'question', question: 'Which function is the right one?', answer: 'Two functions call GetLocalTime, GetDateFormatW and GetTimeFormatW, so both make a text from the time. But the big one also calls StartDocW and StartPage: it prints, and needs the date for the top of the page. The small one is the function that you look for.' },
      { kind: 'question', question: 'How does the text get into the document?', answer: 'With SendMessageW and the number 0xc2. This is the message EM_REPLACESEL: it replaces the selected text in a text field, or adds the text where the cursor stands.' },
      { kind: 'question', question: 'Several calls to the same small function stand before that. What does it do?', answer: 'It gets a buffer, its size and another text each time. It adds the time, a space and the date to the buffer, one after the other. A good name is append_text.' },
    ],
  },
  {
    id: 'malware',
    title: 'Study malware safely',
    goal: 'Know the usual tricks, and protect yourself.',
    parts: [
      { kind: 'warning', text: 'Use a virtual machine without access to your files or your network. Keep samples in a ZIP file with a password, and change the ending to .bin so that a double click does not start them.' },
      { kind: 'text', text: 'Reading a file with Odin Eye does not run it; only the debugger does. But you also copy, unpack and move the file, and there mistakes happen.' },
      { kind: 'text', text: 'These groups of imports are worth a look. Each one also has honest uses:' },
      { kind: 'table', rows: [
        ['VirtualAllocEx, WriteProcessMemory, CreateRemoteThread', 'Puts code into another program and runs it there.'],
        ['RegSetValueExW with a path that ends in "Run"', 'Starts again each time you sign in.'],
        ['CryptEncrypt, BCryptEncrypt with FindFirstFileW', 'Goes through files and encrypts them, as ransomware does.'],
        ['SetWindowsHookExW, GetAsyncKeyState', 'Can see which keys are pressed.'],
        ['IsDebuggerPresent, gs + 0x60', 'Checks whether somebody watches the program.'],
        ['ptrace, memfd_create', 'On Linux: can change other programs, or run one that is only in memory.'],
        ['Only LoadLibrary and GetProcAddress', 'The other functions are looked up later, so the list does not show them.'],
      ] },
      { kind: 'text', text: 'What you find helps others: the SHA-256 of the file, web addresses, file names and registry keys. Security teams look for exactly these.' },
      { kind: 'text', text: 'You can search for the SHA-256 on virustotal.com to see whether the file is known. Only the number is sent. If you upload the file itself, others can download it, so do not do this with private files.' },
      { kind: 'question', question: 'A program has only five imports, and the randomness of its biggest section is 7.9. What do you do?', answer: 'It is packed. The code that you can see only unpacks the rest. Look for the name of the packer in the names of the sections and in the texts. For some, such as UPX, there is a tool that unpacks the file without running it.' },
    ],
  },
];

/** Words that come up again and again. */
export const WORDS: [string, string][] = [
  ['Address', 'The number of a place in memory.'],
  ['Compiler', 'Turns source code into machine code.'],
  ['Decompiler', 'Goes the other way, as far as possible. The Rust view is a simple one.'],
  ['DLL', 'A library: functions that several programs share.'],
  ['Emulator', 'An invented processor. It calculates code without running the program.'],
  ['Export', 'A function that a library offers to others.'],
  ['Function', 'A piece of code with one task. Others can call it.'],
  ['Hexadecimal', 'Numbers with 16 digits: after 9 come a to f. They start with 0x.'],
  ['Image base', 'The address where the program wants to stand in memory.'],
  ['Import', 'A function from another library that the program uses.'],
  ['Packed', 'The real content is compressed or encrypted and only appears when the program runs.'],
  ['PE, ELF', 'The form of program files for Windows and for Linux.'],
  ['Register', 'One of the few small places inside the processor that hold a number.'],
  ['SHA-256', 'A number that is different for each file. It is used like a fingerprint.'],
  ['Stack', 'Memory for the variables of the functions that are running.'],
];
