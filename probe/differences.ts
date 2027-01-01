// Compares two results of `compare-workbooks.ts`. `bun probe/differences.ts BEFORE AFTER [NAMES]`.
// Groups the files by what differs, with one example each, and writes the names of all that differ.
import { writeFileSync } from "node:fs";

const [before = "", after = "", list = ""] = process.argv.slice(2);
type Told = { names: unknown[]; sheets: Record<string, unknown>[]; problems: [string, string][] };
type Line = { name: string; failed?: string; opened?: Told; again?: Told };
const read = async (path: string) =>
  new Map((await Bun.file(path).text()).trim().split("\n").map((line) => [JSON.parse(line).name as string, JSON.parse(line) as Line]));
const [olds, news] = [await read(before), await read(after)];

const groups = new Map<string, { count: number; example: string }>();
const differ = new Set<string>();
function note(name: string, what: string, example: string) {
  differ.add(name);
  const group = groups.get(what) ?? { count: 0, example: `${name}: ${example}` };
  group.count++;
  groups.set(what, group);
}
const short = (value: unknown) => JSON.stringify(value)?.slice(0, 260) ?? "nothing";
const plain = (message: string) => message.replaceAll(/"[^"]*"|'[^']*'|\d+/gu, "#").slice(0, 110);

for (const [name, old] of olds) {
  const now = news.get(name);
  if (!now) {
    note(name, "missing in the new result", "");
    continue;
  }
  if (old.failed !== now.failed) {
    note(name, `failed: ${plain(old.failed ?? "no")} -> ${plain(now.failed ?? "no")}`, now.failed ?? old.failed ?? "");
  }
  for (const when of ["opened", "again"] as const) {
    const [one, other] = [old[when], now[when]];
    if (!one || !other) continue;
    if (short(one.names) !== short(other.names) || JSON.stringify(one.names) !== JSON.stringify(other.names)) {
      const lost = one.names.filter((own) => !other.names.some((its) => JSON.stringify(its) === JSON.stringify(own)));
      const came = other.names.filter((own) => !one.names.some((its) => JSON.stringify(its) === JSON.stringify(own)));
      note(name, `${when}: names`, `-${lost.length} +${came.length} ${short(lost[0])} -> ${short(came[0])}`);
    }
    for (const [index, sheet] of one.sheets.entries()) {
      const its = other.sheets[index] ?? {};
      for (const key of Object.keys(sheet)) {
        if (JSON.stringify(sheet[key]) === JSON.stringify(its[key])) continue;
        note(name, `${when}: ${key}`, `${String(sheet.name)} ${short(sheet[key])} -> ${short(its[key])}`);
      }
    }
    const told = (problems: [string, string][]) => problems.map(([code, message]) => `${code}: ${message}`);
    const [was, is] = [told(one.problems), told(other.problems)];
    for (const text of was.filter((own) => !is.includes(own))) note(name, `${when}: no longer told: ${plain(text)}`, text);
    for (const text of is.filter((own) => !was.includes(own))) note(name, `${when}: newly told: ${plain(text)}`, text);
  }
}
console.log(`${olds.size} and ${news.size} files, ${differ.size} differ`);
for (const [what, { count, example }] of [...groups].sort(([, one], [, other]) => other.count - one.count)) {
  console.log(`${count}\t${what}\n\t\t${example.slice(0, 560)}`);
}
if (list) writeFileSync(list, [...differ].join("\n"));
