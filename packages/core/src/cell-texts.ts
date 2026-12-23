/**
 * The texts of many cells as one text and where each starts and ends in it.
 * The engine reads them in place, and a cell's own string is cut out only
 * when something asks for it.
 */
export class CellTexts {
  /** A start and an end for each cell, in order, as UTF-16 offsets. */
  constructor(
    readonly text: string,
    readonly spans: Uint32Array,
  ) {}

  static from(texts: readonly string[]): CellTexts {
    const spans = new Uint32Array(2 * texts.length);
    let end = 0;
    for (let index = 0; index < texts.length; index++) {
      spans[2 * index] = end;
      end += texts[index]?.length ?? 0;
      spans[2 * index + 1] = end;
    }

    return new CellTexts(texts.join(""), spans);
  }

  /** The first UTF-16 unit of a cell's text, read without cutting the text out. */
  firstUnitAt(index: number): number {
    const start = this.spans[2 * index] ?? 0;
    return start === this.spans[2 * index + 1] ? Number.NaN : this.text.charCodeAt(start);
  }

  at(index: number): string {
    return this.text.slice(this.spans[2 * index], this.spans[2 * index + 1]);
  }
}
