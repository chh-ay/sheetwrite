/**
 * A name without quotes: everything up to the next sign of DAX, so letters and marks of any script.
 * Whether it names a table is for the list of tables to say.
 */
const DAX_NAME = String.raw`[^\s\d"'()\[\]{},;+\-*/^&|=<>][^\s"'()\[\]{},;+\-*/^&|=<>]*`;

/**
 * A DAX string, comment, bracketed column or measure name, quoted table
 * name, or name with the `(` or `[` after it; or other DAX text.
 */
export const DAX_PIECES = new RegExp(
  String.raw`"(?:[^"]|"")*"|--[^\n]*|//[^\n]*|/\*[\s\S]*?\*/|\[(?:[^\]]|\]\])*\]|'((?:[^']|'')+)'|(${DAX_NAME})(?=(?:\s*([(\[]))?)|\d+(?:\.\d*)?(?:[eE][+\-]?\d+)?|[\s\S]`,
  "gu",
);

/** How Excel's DAX names the table `name`: with quotes, unless it is a plain word. */
export function daxTable(name: string): string {
  return /^[A-Za-z_][\w.]*$/u.test(name) ? name : `'${name.replaceAll("'", "''")}'`;
}

/** `formula` with each name of a table, as `spell` writes it. `piece` is how it stands there. */
export function withDaxTables(
  formula: string,
  spell: (table: string, piece: string) => string,
): string {
  return formula.replace(
    DAX_PIECES,
    (piece: string, quoted?: string, name?: string, opener?: string) => {
      const table = quoted?.replaceAll("''", "'") ?? (opener === "(" ? undefined : name);
      return table === undefined ? piece : spell(table, piece);
    },
  );
}
