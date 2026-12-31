/** The question to the assistant and its answer. It lives longer than the page that shows it. */

type State = { readonly prompt: string; readonly answer: string; readonly isAsking: boolean };

const NOTHING: State = { prompt: '', answer: '', isAsking: false };

export class Talk {
  /** The file that it is about. */
  private file = '';
  private state = NOTHING;
  /** Counts the questions, so that a late answer never stands below another question. */
  private number = 0;
  private readonly listeners = new Set<() => void>();

  /** Calls `listener` after each change, until the returned function is called. */
  readonly listen = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };

  /** What was asked about this file. Another file starts with nothing. */
  about(file: string): State {
    return file === this.file ? this.state : NOTHING;
  }

  /** Begins again with a new question. */
  start(file: string, prompt: string): void {
    this.file = file;
    this.number += 1;
    this.change({ ...NOTHING, prompt });
  }

  /** The user changed the question. */
  write(prompt: string): void {
    this.change({ ...this.state, prompt });
  }

  async ask(send: () => Promise<string>): Promise<void> {
    const { number } = this;
    this.change({ ...this.state, answer: '', isAsking: true });
    let answer = '';
    try {
      answer = await send();
    } finally {
      if (number === this.number) this.change({ ...this.state, answer, isAsking: false });
    }
  }

  private change(state: State): void {
    this.state = state;
    for (const listener of this.listeners) listener();
  }
}
