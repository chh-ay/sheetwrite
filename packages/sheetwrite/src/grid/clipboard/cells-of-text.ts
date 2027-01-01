const CHARACTERS_MAX = 32 * 1024 * 1024;
const ROWS_MAX = 1_048_576;
const COLUMNS_MAX = 16_384;
const CELLS_MAX = 4_194_304;

/** A block of texts, column by column, as the engine takes it. */
export interface TextBlock {
  readonly rows: number;
  readonly cols: number;
  readonly texts: readonly string[];
}

/**
 * Cuts a pasted text into cells, by the rules that CSV files are read with: a field may be
 * quoted and then hold tabs, line breaks and doubled quotes. `null` when it's too large.
 */
export function cellsOfText(text: string): TextBlock | null {
  if (text.length > CHARACTERS_MAX) return null;

  const rows: string[][] = [];
  let row: string[] = [];
  let cellCount = 0;
  let index = text.startsWith("\ufeff") ? 1 : 0;
  while (index < text.length) {
    const quoted = text[index] === '"' ? readQuoted(text, index) : { content: "", end: index };
    const end = endOfCell(text, quoted.end);
    row.push(quoted.content + text.slice(quoted.end, end));
    cellCount += 1;
    if (row.length > COLUMNS_MAX || cellCount > CELLS_MAX) return null;

    index = end + (text.startsWith("\r\n", end) ? 2 : 1);
    if (text[end] === "\t" && index < text.length) continue;

    if (text[end] === "\t") row.push("");
    rows.push(row);
    row = [];
    if (rows.length > ROWS_MAX) return null;
  }

  const cols = Math.max(0, ...rows.map(({ length }) => length));
  if (rows.length * cols > CELLS_MAX) return null;
  const columns = Array.from({ length: cols }, (_, column) =>
    rows.map((cells) => cells[column] ?? ""),
  );
  return { rows: rows.length, cols, texts: columns.flat() };
}

function endOfCell(text: string, start: number): number {
  let end = start;
  while (end < text.length && text[end] !== "\t" && text[end] !== "\n" && text[end] !== "\r")
    end += 1;
  return end;
}

function readQuoted(text: string, start: number): { content: string; end: number } {
  let content = "";
  let index = start + 1;
  for (;;) {
    const quote = text.indexOf('"', index);
    if (quote < 0) return { content: content + text.slice(index), end: text.length };

    content += text.slice(index, quote);
    if (text[quote + 1] !== '"') return { content, end: quote + 1 };
    content += '"';
    index = quote + 2;
  }
}
