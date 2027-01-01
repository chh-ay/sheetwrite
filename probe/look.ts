// Shows for files whose size, hierarchy or failure differs what both results say.
// `bun probe/look.ts BEFORE AFTER`
const [before = "", after = ""] = process.argv.slice(2);
type Told = { names: unknown[]; sheets: { name: string; size: number[]; cells: number; tables: unknown[]; headers: unknown[] }[]; problems: [string, string][] };
type Line = { name: string; failed?: string; opened?: Told; again?: Told };
const read = async (path: string) =>
  new Map((await Bun.file(path).text()).trim().split("\n").map((line) => [JSON.parse(line).name as string, JSON.parse(line) as Line]));
const [olds, news] = [await read(before), await read(after)];
const text = (value: unknown, length = 300) => (JSON.stringify(value) ?? "nothing").slice(0, length);
for (const [name, old] of olds) {
  const now = news.get(name);
  if (!now) continue;
  const sizes = (told?: Told) => told?.sheets.map((sheet) => sheet.size) ?? [];
  if (old.opened && now.opened && text(sizes(old.opened), 9999) !== text(sizes(now.opened), 9999)) {
    for (const [index, sheet] of old.opened.sheets.entries()) {
      const its = now.opened.sheets[index];
      if (text(sheet.size) === text(its?.size)) continue;
      console.log(`SIZE ${name} ${sheet.name}: ${text(sheet.size)} -> ${text(its?.size)}, cells ${sheet.cells} -> ${its?.cells}, tables ${text(sheet.tables.map((one) => (one as { range: unknown }).range))} -> ${text(its?.tables.map((one) => (one as { range: unknown }).range))}`);
      console.log(`     told ${text(old.opened.problems)} -> ${text(now.opened.problems)}`);
    }
  }
  const told = (own?: Told) => own?.problems.map(([, message]) => message).filter((message) => /hierarch|model/iu.test(message)) ?? [];
  if (text(told(old.again), 9999) !== text(told(now.again), 9999)) {
    console.log(`MODEL ${name}\n     again ${text(told(old.again), 700)}\n       ->  ${text(told(now.again), 700)}`);
  }
  if (now.failed && old.failed !== now.failed) console.log(`FAILS ${name}: ${old.failed} -> ${now.failed}`);
}
const failures = new Map<string, number>();
for (const { failed } of news.values()) {
  if (failed) failures.set(failed.replaceAll(/"[^"]*"|\d+/gu, "#").slice(0, 120), (failures.get(failed.replaceAll(/"[^"]*"|\d+/gu, "#").slice(0, 120)) ?? 0) + 1);
}
for (const [what, count] of [...failures].sort(([, one], [, other]) => other - one)) console.log(`FAILED ${count} ${what}`);
