const WORDS = /\S*\s*/g;
/** Joined emoji and letters with marks stay whole. */
const signs = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Breaks a text behind its blanks, and inside a word only when it's wider than the cell. */
export function wrapText(
  text: string,
  linesMax: number,
  fits: (line: string) => boolean,
): string[] {
  const lines: string[] = [];
  for (const paragraph of text.split(/\r?\n/)) {
    let line = "";
    for (const word of fits(paragraph) ? [paragraph] : (paragraph.match(WORDS) ?? [])) {
      if (lines.length >= linesMax) return lines;
      if (fits(line + word)) {
        line += word;
        continue;
      }
      if (line !== "") lines.push(line);
      line = "";
      if (fits(word)) {
        line = word;
        continue;
      }
      for (const { segment } of signs.segment(word)) {
        if (line !== "" && !fits(line + segment)) {
          lines.push(line);
          line = "";
          if (lines.length >= linesMax) return lines;
        }
        line += segment;
      }
    }
    lines.push(line);
  }
  return lines.slice(0, linesMax);
}
