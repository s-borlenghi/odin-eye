import type { RustLine } from '../../api.ts';
import { t } from '../../languages/index.ts';
import { noteOf } from './knownFunctions.ts';

/**
 * Says in simple words what a line of the Rust view does. Only fixed rules for the lines that
 * `src/analysis/pseudocode/write.rs` can write; what they do not know gets no explanation.
 */

const LONGEST_PART = 70;
/** Nobody can read a longer line, and brackets inside of brackets would take long. */
const LONGEST_LINE = 4000;

/** Bytes that are seen as several numbers: `f32x4(xmm0)`. */
const SEVERAL = /\b[fiu]\d+x\d+\b/;

/** What a line changes: a variable, a field of a structure or an item of a list. */
const PLACE = String.raw`(\w+(?:[.[].*?)?)`;
const KEPT = new RegExp(`^${PLACE} = (.*);$`);
const CHANGED = new RegExp(`^${PLACE} ([-+*/%&|^]|<<|>>)= (.*);$`);
/** A line that only says which type a field has. */
const FIELD = /^(\w+): (.+),$/;

type Marks = Pick<RustLine['marks'][number], 'word' | 'id'>[];

/** How many bytes a field is behind the start of its structure, also if the user named it. */
function placeOf(field: string, marks: Marks): string | undefined {
  const mark = marks.find(({ word, id }) => word === field && id.startsWith('field '));
  const distance = mark?.id.split(' ').at(-1) ?? field.match(/^field_([0-9a-f]+)$/)?.[1];
  return distance && (distance === '0' ? '0' : `0x${distance}`);
}

/** What the line does, and then what the words in it mean. O(n) steps for n letters, for each of a few signs. */
export function explain(text: string, isTable = false, marks: Marks = []): string[] {
  if (text.length > LONGEST_LINE) return [];
  const unsure = text.match(/^\/\/ Not shown: the saved ([\w, ]+)\./);
  if (unsure) return [t('The saved registers {names} are not shown. The program calculates an address on the stack, and it could also lead there. If in doubt, look at the list, which shows the exact code.', { names: unsure[1]! })];
  const code = text.replace(/ \/\/ [^"]*$/, '').trim();
  return [...action(code, isTable, marks), ...words(code, marks)];
}

/** Lines of a function whose order is kept in `next`. */
export const hasTable = (lines: readonly { text: string }[]) => lines.some(({ text }) => text.startsWith('let mut next = '));

function action(code: string, isTable: boolean, marks: Marks): string[] {
  let found: RegExpMatchArray | null;
  if (code.startsWith('//')) return [];
  if (/^struct \w+ \{/.test(code)) return [t('A structure: values that stand side by side in memory. Odin Eye found it in the way this function uses an address.')];
  const distance = (found = code.match(FIELD)) && placeOf(found[1]!, marks);
  if (found && distance) {
    return [t('A field of the structure. It begins {distance} bytes behind the start, and its type is {type}.', { distance, type: found[2]! })];
  }
  if ((found = code.match(/^fn .*?\((.*)\)(?: -> (.+))? \{$/))) {
    return [
      found[1]
        ? t('The function starts here. It probably gets these values: {values}.', { values: found[1] })
        : t('The function starts here. No values that it gets were found.'),
      ...(found[2] ? [t('It gives back a value of this type: {type}.', { type: found[2] })] : []),
    ];
  }
  if ((found = code.match(/^if (.*) \{ return (.*); \}$/))) {
    return [t('If this is true, the function ends with the call in this line: {question}.', { question: question(found[1]!) }), ...call(found[2]!)];
  }
  if ((found = code.match(/^(?:\} else )?if (.*) \{$/))) {
    const is = { question: question(found[1]!) };
    return [code.startsWith('}')
      ? t('If nothing above was true, the lines inside run if this is true: {question}.', is)
      : t('The lines inside only run if this is true: {question}.', is)];
  }
  if (code === '} else {') return [t('The lines inside run if the question above was not true.')];
  if ((found = code.match(/^(?:'\w+: )?while (.*) \{$/))) {
    return [t('The lines inside repeat as long as this is true: {question}.', { question: question(found[1]!) })];
  }
  if (/^(?:'\w+: )?loop \{$/.test(code)) {
    return [isTable
      ? t('This function jumps in a way that `if` and loops cannot show. So each round runs one part, and `next` says which one.')
      : t('The lines inside repeat until a line in it leaves the loop.')];
  }
  if ((found = code.match(/^'(to_\w+): \{$/))) {
    return [t('A group of lines. `break` with the name {name} leaves it and goes on behind its end.', { name: found[1]! })];
  }
  if ((found = code.match(/^break '(to_\w+)/))) {
    return [t('Skips the rest and goes on behind the end of the group {name}.', { name: found[1]! })];
  }
  if ((found = code.match(/^(break|continue) '(at_\w+)/))) {
    return [found[1] === 'break'
      ? t('Leaves the loop {name} and goes on behind its end.', { name: found[2]! })
      : t('Starts the next round of the loop {name}.', { name: found[2]! })];
  }
  if (code.startsWith('break')) return [t('Leaves the loop and goes on behind its end.')];
  if (code.startsWith('continue')) return [t('Starts the next round of the loop.')];
  if (code === '}' || code === '};') return [t('The end of a part that started further up.')];
  if (code.startsWith('unreachable!')) return [t('The program does not go on here.')];
  if (code.startsWith('asm!(')) return [t('An instruction that has no simple Rust. It is shown as it stands in the list.')];
  if (/^(?:let mut )?next = /.test(code)) return [t('Chooses which part runs in the next round.')];
  if (code === 'match next {') return [t('Goes to the part that `next` names.')];
  if ((found = code.match(/^match (.*) \{$/))) {
    return [t('Chooses one of the cases inside. Which one depends on {value}.', { value: short(found[1]!) })];
  }
  if (code.startsWith('_ => ')) return [t('This runs in all other cases.')];
  if ((found = code.match(/^([^"]*?) => (?:\{|return (.*),|.*)$/))) {
    return [isTable && code.endsWith('{')
      ? t('The part that `next` calls {name}.', { name: found[1]! })
      : t('This runs if the value is {values}.', { values: short(found[1]!.replaceAll(' | ', ', ').replaceAll('..=', '–')) }),
    ...(found[2] ? leave(found[2]) : [])];
  }
  if (code === 'return;') return [t('The function ends here. It gives back nothing.')];
  if ((found = code.match(/^return (.*);$/))) return leave(found[1]!);
  if ((found = code.match(/^cpu::prefetch\((.*)\);$/))) {
    return [t('Fetches the memory at {place} early, so that it is there when the program needs it. This changes nothing.', { place: short(found[1]!) })];
  }
  if (/^cpu::(?:v?ldmxcsr|fldcw)\(/.test(code)) return [t('Sets how the processor calculates with decimal numbers, for example how it rounds.')];
  if (code.startsWith('cpu::')) return [t('An instruction that has no simpler words in Rust.')];
  if ((found = code.match(/^float_argument\((.*)\);$/))) {
    return [t('The next call gets this decimal number: {value}.', { value: short(found[1]!) })];
  }
  if ((found = code.match(KEPT)) && SEVERAL.test(found[2]!)) {
    return [t('Calculates with several numbers at once, and keeps the result in {name}.', { name: found[1]! })];
  }
  if ((found = code.match(/^write::<[uf]\d+>\((.*)\);$/))) {
    const [place, value] = split(found[1]!, ', ');
    return [t('Writes {value} into memory. The address is {place}.', { value: short(value ?? ''), place: short(place!) })];
  }
  const step = atOnce(code);
  if (step.length > 0) return step;
  if ((found = code.match(/^push\((.*)\);$/))) {
    return [t('Puts {value} on the stack. Often it is a value for the next call.', { value: short(found[1]!) })];
  }
  if ((found = code.match(/^(\w+) = pop\(\);$/))) {
    return [t('Takes the top value from the stack and keeps it in {name}.', { name: found[1]! })];
  }
  if ((found = code.match(/^let target = (.*);$/))) {
    return [t('The program goes on at an address that is only known while it runs: {value}.', { value: short(found[1]!) })];
  }
  if ((found = code.match(/^(?:let )?(is_[0-9a-f]+) = (.*);$/))) {
    return [t('Keeps the answer to this question for later, in {name}: {question}.', { name: found[1]!, question: question(found[2]!) })];
  }
  if ((found = code.match(CHANGED))) return [change(found[1]!, found[2]!, short(found[3]!))];
  if ((found = code.match(KEPT))) return keep(found[1]!, found[2]!);
  return call(code.replace(/;$/, ''));
}

/** What the processor does in one go. It is written like a call. */
function atOnce(code: string): string[] {
  const found = code.match(/^(?:(\w+) = )?(copy|fill|fast_fail|atomic_\w+)(?:::<u(\d+)>)?\((.*)\);$/);
  if (!found) return [];
  const [, result, name, bits] = found;
  const [first = '', second = '', third = ''] = split(found[4]!, ', ').map(short);
  const bytes = Number(bits) / 8;
  const before = result ? [t('{name} gets the number that was there before.', { name: result })] : [];
  switch (name) {
    case 'copy': return [t('Copies numbers in memory from {from} to {to}. How many: {count}. Bytes of each one: {bytes}.', { from: first, to: second, count: third, bytes })];
    case 'fill': return [t('Writes {value} into memory again and again, from {place} on. How many times: {count}. Bytes of each one: {bytes}.', { value: second, place: first, count: third, bytes })];
    case 'fast_fail': return [t('Ends the program at once, because something is badly wrong. The number says what: {value}.', { value: first })];
    case 'atomic_add': return [t('Adds {value} to the number in memory at {place}. No other thread can come between.', { value: second, place: first }), ...before];
    case 'atomic_subtract': return [t('Takes {value} away from the number in memory at {place}. No other thread can come between.', { value: second, place: first }), ...before];
    case 'atomic_set_bit': return [t('Sets bit {value} of the number in memory at {place} to 1. No other thread can come between.', { value: second, place: first })];
    case 'atomic_clear_bit': return [t('Sets bit {value} of the number in memory at {place} to 0. No other thread can come between.', { value: second, place: first })];
    case 'atomic_exchange': return [t('Writes {value} into memory at {place}. No other thread can come between.', { value: second, place: first }), ...before];
    case 'atomic_compare_exchange': return [t('If the number in memory at {place} is {old}, it becomes {value}. No other thread can come between.', { place: first, old: second, value: third }), ...before];
    default: return [t('Changes bits of the number in memory at {place} with {value}. No other thread can come between.', { value: second, place: first }), ...before];
  }
}

function leave(value: string): string[] {
  const choice = choose(value);
  if (choice) return [t('The function ends here. It gives back {yes} if this is true: {question}. If not, it gives back {no}.', choice)];
  const called = call(value);
  if (called.length > 0) return [t('The function ends with this call and gives back its answer.'), ...called];
  return [t('The function ends here and gives back {value}.', { value: short(value) })];
}

function keep(name: string, value: string): string[] {
  const choice = choose(value);
  if (choice) return [t('Keeps {yes} in {name} if this is true: {question}. If not, it keeps {no}.', { name, ...choice })];
  const called = call(value);
  if (called.length > 0) return [...called, t('The answer is kept in {name}.', { name })];
  return [t('Keeps {value} in {name}.', { value: short(value), name })];
}

function change(name: string, sign: string, value: string): string {
  const values = { name, value };
  switch (sign) {
    case '+': return t('Adds {value} to {name}.', values);
    case '-': return t('Takes {value} away from {name}.', values);
    case '*': return t('Multiplies {name} by {value}.', values);
    case '/': return t('Divides {name} by {value}.', values);
    case '%': return t('Divides {name} by {value} and keeps what is left over.', values);
    case '&': return t('Keeps only those bits of {name} that are also set in {value}.', values);
    case '|': return t('Sets those bits of {name} that are set in {value}.', values);
    case '^': return t('Turns round those bits of {name} that are set in {value}.', values);
    case '<<': return t('Moves the bits of {name} to the left by {value}. Each step doubles the number.', values);
    default: return t('Moves the bits of {name} to the right by {value}. Each step halves the number.', values);
  }
}

/** Ways to write a calculation that look like calls. */
const NO_CALLS = /^(?:read::|cpu::|f\d+::|round_to_i\d+$|pop$|flags$|jumps$|unknown$|signed_multiply_high$|multiply_high$)/;

/** What a call does, or nothing if the code is no call. */
function call(code: string): string[] {
  const found = code.match(/^([A-Za-z_][\w:]*)\((.*)$/);
  if (!found || NO_CALLS.test(found[1]!)) return [];
  let name = found[1]!;
  let end = endOf(code, name.length);
  let isKnown = true;
  let open = name.length;
  if (name === 'call') {
    const place = code.slice(5, end);
    isKnown = /^0x[0-9a-f]+$/.test(place);
    name = place;
    open = end + 1;
    if (code[open] !== '(') return [];
    end = endOf(code, open);
  }
  if (end !== code.length - 1) return [];
  const given = code.slice(open + 1, end);
  const note = noteOf(name);
  return [
    isKnown
      ? t('Calls the function {name}.', { name: short(name) })
      : t('Calls a function whose address is only known while the program runs: {value}.', { value: short(name) }),
    ...(note ? [t(note)] : []),
    ...(given ? [t('It probably gets: {values}.', { values: short(given) })] : []),
  ];
}

/** `if question { yes } else { no }`, also in brackets and with another type. */
function choose(value: string): { question: string; yes: string; no: string } | null {
  const found = bare(value.replace(/\) as u\d+$/, ')')).match(/^if ([^{}]*) \{ ([^{}]*) \} else \{ ([^{}]*) \}$/);
  return found && { question: question(found[1]!), yes: short(found[2]!), no: short(found[3]!) };
}

/** A question in words. */
function question(code: string): string {
  if (code.startsWith('(') && endOf(code, 0) === code.length - 1 && code.includes('.is_nan()')) return question(code.slice(1, -1));
  const none = code.match(/^([\w.]+)\.is_nan\(\)$/);
  if (none) return t('{a} is no valid number', { a: none[1]! });
  for (const [sign, join] of [[' || ', 'or'], [' && ', 'and']] as const) {
    const [first, ...rest] = split(code, sign);
    if (rest.length > 0) {
      return rest.reduce((a, part) => (
        join === 'or' ? t('{a}, or {b}', { a, b: question(part) }) : t('{a}, and {b}', { a, b: question(part) })
      ), question(first!));
    }
  }
  if (code.startsWith('!') && split(code, ' ').length === 1) return t('{a} is not true', { a: short(bare(code.slice(1))) });
  for (const sign of ['==', '!=', '<=', '>=', '<', '>'] as const) {
    const [left, right, more] = split(code, ` ${sign} `);
    if (right === undefined || more !== undefined) continue;
    const [value, bits, others] = split(bare(left!), ' & ');
    if (bits !== undefined && others === undefined && right === '0' && !/ [|^] /.test(left!)) {
      const values = { a: short(value!), b: short(bits) };
      if (sign === '!=') return t('{a} has a bit that is also set in {b}', values);
      if (sign === '==') return t('{a} has no bit that is set in {b}', values);
    }
    return compare(sign, { a: short(bare(left!)), b: short(bare(right)) });
  }
  return /^is_[0-9a-f]+$/.test(code) ? t('{a} is true', { a: code }) : short(code);
}

function compare(sign: '==' | '!=' | '<=' | '>=' | '<' | '>', values: { a: string; b: string }): string {
  switch (sign) {
    case '==': return t('{a} is equal to {b}', values);
    case '!=': return t('{a} is not equal to {b}', values);
    case '<=': return t('{a} is at most {b}', values);
    case '>=': return t('{a} is at least {b}', values);
    case '<': return t('{a} is less than {b}', values);
    case '>': return t('{a} is greater than {b}', values);
  }
}

/** What the words of a line mean, each one only once. */
function words(text: string, marks: Marks): string[] {
  // An instruction that is shown as it is has its own words, and texts have none.
  if (text.startsWith('asm!(')) return [];
  const code = text.replace(/"(?:[^"\\]|\\.)*"/g, '""');
  const notes: string[] = [];
  const all = (pattern: RegExp) => [...new Set(code.match(pattern))].join(', ');
  const own = all(/(?<!&)\blocal_[0-9a-f]+\b/g);
  const given = all(/\barg_[0-9a-f]+\b/g);
  const outer = all(/\bstack_[0-9a-f]+\b/g);
  const registers = all(/\b(?:[re](?:ax|bx|cx|dx|si|di|sp|bp)|[abcd][xlh]|[sd]il?|[sb]pl?|r(?:8|9|1[0-5])[dwb]?|[xy]?mm\d+)(?:_\d+)?\b/g);
  const places = all(/&(?:local|arg|stack)_[0-9a-f]+\b/g);
  if (registers) notes.push(t('Registers, where the processor keeps values while it works: {names}.', { names: registers }));
  if (own) notes.push(t('Variables of this function: {names}.', { names: own }));
  if (given) notes.push(t('Values from the caller: {names}.', { names: given }));
  if (outer) notes.push(t('Values on the stack that belong to another part of the code: {names}.', { names: outer }));
  const answers = code.startsWith('let is_') ? '' : all(/\bis_[0-9a-f]+\b/g);
  if (answers) notes.push(t('Answers to questions that were asked further up: {names}.', { names: answers }));
  if (places) notes.push(t('Not the value, but the address where it is: {names}.', { names: places }));
  const floats = all(/\bfloat_(?!argument\b|flags\b)\d+(?:_\d+)?\b/g);
  if (floats) notes.push(t('Decimal numbers in the older part of the processor: {names}. There it calculates with a few more digits than f64.', { names: floats }));
  if (/\bfloat_flags/.test(code)) notes.push(t('float_flags: what a comparison of decimal numbers found out.'));
  const group = code.match(/\b([fiu]\d+)x(\d+)\b/);
  if (group) notes.push(t('{type}: the same bytes, seen as a group of {count} numbers of the kind {kind}. Each one is calculated on its own.', { type: group[0], count: group[2]!, kind: group[1]! }));
  for (const [word, note] of groupWords(code)) if (word.test(code)) notes.push(note);
  const fields = [...code.matchAll(/[\w)\]]\.([A-Za-z_]\w*)\b(?!\()/g)].map(([, name]) => ({ name: name!, distance: placeOf(name!, marks) }));
  const field = fields.find(({ distance }) => distance);
  if (field) notes.push(t('{name}: the value {distance} bytes behind the address on the left side of the point. The structure stands above the function.', { name: `.${field.name}`, distance: field.distance! }));
  if (/[\w)]\[[^\]]/.test(code) && !SEVERAL.test(code)) notes.push(t('list[2]: one value in a list. The number says which one, and the first one is 0.'));
  const structure = code.match(/&mut (\w+)/);
  if (structure) notes.push(t('&mut {name}: the address of a structure {name}.', { name: structure[1]! }));
  const list = code.match(/&mut \[(?:[uf](\d+)|&)/);
  if (list) notes.push(list[1]
    ? t('&mut [{type}]: the address of a list. Bytes of each value in it: {count}.', { type: list[0].slice(6), count: Number(list[1]) / 8 })
    : t('&mut [&mut …]: the address of a list of addresses.'));
  const size = code.match(/\bread::<([uf](\d+))>/);
  if (size) notes.push(t('read::<{type}>(…): the number that is in memory at this address. Its size in bytes: {count}.', { type: size[1]!, count: Number(size[2]) / 8 }));
  if (/\bf(?:32|64)\b|\d\.\d/.test(code)) notes.push(t('f32, f64, 2.5: numbers that can have something behind the point. f64 is more exact.'));
  if (/(?:to|from)_bits\(/.test(code)) notes.push(t('to_bits, from_bits: the same bytes, once as a whole number and once as a decimal number.'));
  if (/\bcpu::(?!prefetch|fldcw|v?ldmxcsr)/.test(code)) notes.push(t('cpu::…: an instruction of the processor, by its own name.'));
  if (/\bround_to_i\d+\(/.test(code)) notes.push(t('round_to_i32(…): the nearest whole number, unless the program has set another way to round.'));
  if (/\.swap_bytes\(\)/.test(code)) notes.push(t('.swap_bytes(): the same bytes in the opposite order. Files and networks often store numbers like this.'));
  if (/\.count_ones\(\)/.test(code)) notes.push(t('.count_ones(): how many bits are 1.'));
  if (/\.(?:trailing|leading)_zeros\(\)/.test(code)) notes.push(t('.trailing_zeros(), .leading_zeros(): how many bits are 0 at the lower or the upper end.'));
  if (/\.sqrt\(\)/.test(code)) notes.push(t('.sqrt(): the square root.'));
  if (/\.abs\(\)/.test(code)) notes.push(t('.abs(): the number without its minus sign.'));
  if (/\b[fg]s\b/.test(code)) notes.push(t('fs, gs: here the system keeps information about the running program and thread.'));
  const part = code.match(/ & !0x((?:ff)+) \|/);
  if (part) notes.push(t('a & !0xff | b: the value a, but its last bytes become b. Bytes that change here: {count}. The others are often only left over.', { count: part[1]!.length / 2 }));
  if (/ as i\d+\b/.test(code)) notes.push(t('as i32 and the like: the number can also be below 0.'));
  if (/ as u(?:8|16)\b/.test(code)) notes.push(t('as u8, as u16: only the last 1 or 2 bytes of the number.'));
  if (/\.rotate_|multiply_high|\bflags\(|\bjumps\(/.test(code)) notes.push(t('This line has a step of the processor that Rust has no sign for. The list shows the exact instructions.'));
  return notes;
}

/** Words that only stand in lines with groups of numbers. */
function groupWords(code: string): [RegExp, string][] {
  if (!SEVERAL.test(code) && !/\bjoin\(/.test(code)) return [];
  return [
    [/\bpick\(/, t('pick(a, b, […]): a new group with numbers from a and b. 0 is the first number of a; those of b are counted on behind them.')],
    [/\bpick_by\(/, t('pick_by(a, b): the numbers in b say which numbers of a are taken.')],
    [/\bmask\(/, t('mask(…): for each number all bits are 1 if the comparison is true, or else 0.')],
    [/\btop_bits\(/, t('top_bits(…): the first bit of each number, put together. Programs use this to see where a comparison was true.')],
    [/\bchoose\(/, t('choose(question, a, b): for each place the number from a if its bit in the question is 1, or else the one from b.')],
    [/\binterleave_/, t('interleave_low, interleave_high: takes the lower or the upper half of both groups and puts their numbers in turn.')],
    [/\bnarrow\(/, t('narrow(a, b): puts both groups into one with shorter numbers. What does not fit becomes the nearest number that does.')],
    [/\bsaturating_/, t('saturating_add, saturating_sub: a result that does not fit becomes the nearest number that does.')],
    [/::splat\(/, t('splat(x): a group with x in every place.')],
    [/\bwith_number\(/, t('with_number(a, place, x): the group a, but with x in this place.')],
    [/(?<!interleave_)\blow\(/, t('low(…): only the lower part of the group.')],
    [/\badd_pairs\(|\bmultiply_add_pairs\(/, t('add_pairs: adds the numbers that stand side by side. multiply_add_pairs multiplies both groups first.')],
    [/\bmultiply_even\(/, t('multiply_even(a, b): multiplies only every second number. The results are twice as long.')],
    [/\bmultiply_high\(/, t('multiply_high(a, b): multiplies, and keeps the upper half of each result.')],
    [/\bsum_of_differences\(/, t('sum_of_differences(a, b): how much the two groups differ in all.')],
    [/\babout_1_over\(/, t('about_1_over(x): 1 divided by x, fast but not exact.')],
    [/\bjoin\(/, t('join(a, b): one long value, with the bytes of a above those of b.')],
  ];
}

/** Cuts code at a sign, but not inside of brackets and texts. */
function split(code: string, sign: string): string[] {
  const parts: string[] = [];
  let start = 0;
  for (let place = 0; place < code.length; place += 1) {
    const letter = code[place]!;
    if (letter === '"' || letter === '(' || letter === '{' || letter === '[') {
      place = endOf(code, place);
    } else if (code.startsWith(sign, place)) {
      parts.push(code.slice(start, place));
      start = place + sign.length;
      place = start - 1;
    }
  }
  return [...parts, code.slice(start)];
}

/** Where the bracket or text that starts at a place ends. */
function endOf(code: string, start: number): number {
  let depth = 0;
  for (let place = start; place < code.length; place += 1) {
    const letter = code[place]!;
    if (letter === '"') {
      for (place += 1; place < code.length && code[place] !== '"'; place += 1) if (code[place] === '\\') place += 1;
    } else if (letter === '(' || letter === '{' || letter === '[') {
      depth += 1;
    } else if (letter === ')' || letter === '}' || letter === ']') {
      depth -= 1;
    }
    if (depth === 0) return place;
  }
  return code.length;
}

/** Without brackets around everything. That a number can be below 0 stands in the words of the line. */
function bare(code: string): string {
  let left = code;
  while (left.startsWith('(') && endOf(left, 0) === left.length - 1) left = left.slice(1, -1);
  const [value, type, more] = split(left, ' as ');
  return more === undefined && /^i\d+$/.test(type ?? '') && split(value!, ' ').length === 1 ? bare(value!) : left;
}

const short = (code: string) => (code.length > LONGEST_PART ? `${code.slice(0, LONGEST_PART)}…` : code);
