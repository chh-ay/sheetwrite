/**
 * A DAX string, comment, bracketed column or measure name, quoted table
 * name, or name with the `(` or `[` after it; or other DAX text.
 */
export const DAX_PIECES =
  /"(?:[^"]|"")*"|--[^\n]*|\/\/[^\n]*|\/\*[\s\S]*?\*\/|\[(?:[^\]]|\]\])*\]|'((?:[^']|'')+)'|([A-Za-z_][\w.]*)(?=(?:\s*([([]))?)|[^"'\-/A-Za-z_[]+|[\s\S]/gu;

/** How DAX names the table `name`. */
export function daxTable(name: string): string {
  return /^[A-Za-z_][\w.]*$/u.test(name) ? name : `'${name.replaceAll("'", "''")}'`;
}

/** `formula` with each table that `names` has, by its lower-case name, under the name given there. */
export function withDaxTables(formula: string, names: ReadonlyMap<string, string>): string {
  return formula.replace(
    DAX_PIECES,
    (piece: string, quoted?: string, name?: string, opener?: string) => {
      const table = quoted?.replaceAll("''", "'") ?? (opener === "(" ? undefined : name);
      const other = table === undefined ? undefined : names.get(table.toLowerCase());
      return other === undefined ? piece : daxTable(other);
    },
  );
}
