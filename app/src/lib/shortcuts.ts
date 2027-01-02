/** All keys that do something, for the page that lists them. */

export const SHORTCUTS: { title: string; rows: { keys: string; title: string }[] }[] = [
  { title: 'Everywhere', rows: [
    { keys: 'Ctrl+O', title: 'Open a program' },
    { keys: 'Ctrl+G', title: 'Go to a name or address' },
    { keys: 'Ctrl+F', title: 'Filter the list' },
    { keys: 'Alt+← →', title: 'The place before, and back again' },
    { keys: 'Ctrl++ −', title: 'Larger or smaller text' },
    { keys: 'Ctrl+0', title: 'Normal text size' },
    { keys: 'F1', title: 'This list' },
  ] },
  { title: 'Code', rows: [
    { keys: '↑ ↓', title: 'Another line' },
    { keys: 'Shift+↑ ↓', title: 'Choose several lines' },
    { keys: 'Enter', title: 'Follow the line' },
    { keys: 'Space', title: 'List, graph or Rust' },
    { keys: 'N', title: 'Name the function' },
    { keys: ';', title: 'Write a comment' },
    { keys: 'V', title: 'Name a variable, structure or field (Rust)' },
    { keys: 'Ctrl+C', title: 'Copy the chosen lines' },
    { keys: 'Esc', title: 'Choose only one line again' },
  ] },
  { title: 'Emulator and debugger', rows: [
    { keys: 'F7', title: 'Step' },
    { keys: 'F8', title: 'Step over' },
    { keys: 'F10', title: 'Step out' },
    { keys: 'F4', title: 'To the line' },
    { keys: 'F9', title: 'Run' },
    { keys: 'F6', title: 'Back (emulator)' },
    { keys: 'F2', title: 'Breakpoint (debugger)' },
    { keys: 'F12', title: 'Pause (debugger)' },
  ] },
  { title: 'Mouse', rows: [
    { keys: 'Right click', title: 'What can be done with this line or row' },
    { keys: 'Double click', title: 'Follow the line' },
    { keys: 'Shift+click', title: 'Choose several lines' },
    { keys: 'Ctrl+wheel', title: 'Make the graph bigger or smaller' },
  ] },
];
