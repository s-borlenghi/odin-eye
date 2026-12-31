/** Keeps the pieces of a long list that were used last, and forgets the others. */
export class Pieces<T> {
  /** From the piece that was not used for the longest time to the newest one. */
  private readonly pieces = new Map<number, T[] | 'reading'>();
  private readonly most: number;

  constructor(most: number) {
    this.most = most;
  }

  /** Says that a piece is needed now. `true` if it must be read. O(1) */
  need(piece: number): boolean {
    const known = this.pieces.get(piece);
    // Put in again at the end: a piece that can be seen must not be the next one to go.
    this.pieces.delete(piece);
    this.pieces.set(piece, known ?? 'reading');
    const oldest = this.pieces.keys().next().value;
    if (this.pieces.size > this.most && oldest !== undefined) this.pieces.delete(oldest);
    return known === undefined;
  }

  /** Stores what was read, if it is still wanted. */
  store(piece: number, rows: T[]): void {
    if (this.pieces.has(piece)) this.pieces.set(piece, rows);
  }

  /** Reading did not work, so it is tried again the next time. */
  forget(piece: number): void {
    this.pieces.delete(piece);
  }

  get(piece: number): T[] | undefined {
    const rows = this.pieces.get(piece);
    return rows === 'reading' ? undefined : rows;
  }
}
