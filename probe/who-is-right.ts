// For files of two results with another sheet size: the area that the file itself fills, by its
// cells and the areas of its array formulas. `bun probe/who-is-right.ts FOLDER BEFORE AFTER`
const [folder = "", before = "", after = ""] = process.argv.slice(2);
type Line = { name: string; opened?: { sheets: { name: string; size: [number, number] }[] } };
const read = async (path: string) =>
  new Map((await Bun.file(path).text()).trim().split("\n").map((line) => [JSON.parse(line).name as string, JSON.parse(line) as Line]));
const [olds, news] = [await read(before), await read(after)];
const place = (reference: string) => {
  const [, letters = "", digits = "0"] = /^\$?([A-Z]+)\$?(\d+)$/u.exec(reference) ?? [];
  return [Number(digits), [...letters].reduce((sum, letter) => sum * 26 + letter.charCodeAt(0) - 64, 0)] as const;
};
const counts = { "as the file, before": 0, "as the file, now": 0, neither: 0 };
for (const [name, old] of olds) {
  for (const [index, sheet] of (old.opened?.sheets ?? []).entries()) {
    const now = news.get(name)?.opened?.sheets[index];
    if (!now || String(now.size) === String(sheet.size)) continue;
    const { stdout } = Bun.spawnSync(["unzip", "-p", `${folder}/${name}`, `xl/worksheets/sheet${index + 1}.xml`]);
    const xml = stdout.toString();
    let [rows, columns] = [0, 0];
    const arrays: string[] = [];
    for (const [, reference = ""] of xml.matchAll(/<c r="([A-Z]+\d+)"/gu)) {
      const [row, column] = place(reference);
      [rows, columns] = [Math.max(rows, row), Math.max(columns, column)];
    }
    for (const [, area = "", text = ""] of xml.matchAll(/<f t="array"[^>]*? ref="([^"]+)"[^>]*>([^<]*)/gu)) {
      arrays.push(`${area} ${text}`);
      const [row, column] = place(area.split(":").at(-1) ?? area);
      [rows, columns] = [Math.max(rows, row), Math.max(columns, column)];
    }
    const own = `${rows},${columns}`;
    const who = own === String(now.size) ? "as the file, now" : own === String(sheet.size) ? "as the file, before" : "neither";
    counts[who]++;
    const blocked = (xml.match(/#SPILL!/gu) ?? []).length;
    console.log(`${name} ${sheet.name}: file ${own}, before ${sheet.size}, now ${now.size}: ${who}; ${blocked} #SPILL!; ${arrays.join(" | ").slice(0, 230)}`);
  }
}
console.log(JSON.stringify(counts));
