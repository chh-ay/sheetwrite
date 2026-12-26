"""Plants one fault at a time and prints which tests fail. Restores each file."""
import re
import subprocess

DOC = "crates/document/src/"
ENG = "crates/engine/src/"
QR = DOC + "edits/plan/query_result.rs"
BY = DOC + "record/by_id.rs"
COND = ENG + "window/conditional.rs"
MADE = ENG + "window/made_rules.rs"
COUNT = ENG + "eval/criteria/counted_values.rs"
RULES = ENG + "window/rules.rs"

FAULTS = [
    ("source not compared", QR, "own.source == stored.source && own.steps == stored.steps", "own.steps == stored.steps"),
    ("steps not compared", QR, "own.source == stored.source && own.steps == stored.steps", "own.source == stored.source"),
    ("cells of the first table not asked", QR, "if !self.workbook.has_nothing(&target.sheet_area(area)) {", "if false {"),
    ("cells not loaded aren't asked", QR, "        self.check_loaded(&target, &target.sheet_area(area))?;\n", ""),
    ("names twice allowed", QR, "find(|name| !keys.insert(name_key(name.as_str())))", "find(|name| !keys.insert(name_key(name.as_str())) && false)"),
    ("locks inside the table not asked", QR, "if !matches!(open.as_slice(), [all] if all.area() == table.area) {", "if false {"),
    ("a formula in the result allowed", QR, "content.is_some_and(|cells| cells.formula_count() > 0)", "content.is_some_and(|cells| cells.formula_count() > 1_000)"),
    ("own header may meet a new one", QR, "own.any(|header| name_key(header) == key)", "own.any(|header| header == \"\" && name_key(header) == key)"),
    ("output columns not remembered", QR, "columns: QueryOutputColumns::new(shown.collect()),", "columns: { let _ = shown; None },"),
    ("own column's formula not filled", QR, "            self.fill_own_columns(sheet, table, fitted, new)", "            { let _ = new; Ok(()) }"),
    ("hidden header is written", QR, "if !table.hides_header {", "if true {"),
    ("no rows: old rows stay", QR, "                    self.add_clear(&target.reference(area))?;", "                    let _ = area;"),
    ("a removed entry comes back", BY, "Some(EntryChange::Changes) => index.place(entry.key()).is_some(),", "Some(EntryChange::Changes) => index.place(entry.key()).is_some() || true,"),
    ("order ignored", BY, "    order.then_with(|| by_key(one, other))", "    let _ = order; by_key(one, other)"),
    ("rules by id, not priority", MADE, "    formats.sort_by_key(|format| format.priority.get());\n", "    let _ = &mut formats;\n"),
    ("stop ignored", COND, "        if reaching.rule.stops_others {\n            self.stopped[slot] = true;\n        }\n", ""),
    ("gaps between areas marked", COND, "let has_gaps = rule.areas.len() > 1;", "let has_gaps = false;"),
    ("rules never renewed", RULES, ".filter(|known| known.revision == revision);", ".filter(|known| known.revision == revision || true);"),
    ("stats kept after a new rule", RULES, "        values_changed();\n        let own", "        let own"),
    ("numeric texts not counted", COUNT, "count_equal(&self.numbers, equal) + count_equal(&self.numeric_texts, equal)", "count_equal(&self.numbers, equal)"),
    ("below average as above", COND, "low: average.is_below,", "low: false,"),
]

print("planting", len(FAULTS), flush=True)
for name, path, old, new in FAULTS:
    source = open(path).read()
    if source.count(old) != 1:
        print(f"## {name}: NOT PLANTED ({source.count(old)})", flush=True)
        continue
    open(path, "w").write(source.replace(old, new))
    try:
        crates = ["-p", "sheetwrite-engine"]
        if path.startswith(DOC):
            crates += ["-p", "sheetwrite-document"]
        done = subprocess.run(
            ["cargo", "test", "-q", "--no-fail-fast", *crates, "--lib", "--test", "*", "--", "--skip", "probes"],
            capture_output=True, text=True)
        text = done.stdout + done.stderr
        failed = sorted(set(re.findall(r"^    ([\w:]+::[\w:]+)$", text, re.M)))
        errors = re.findall(r"^error.*", text, re.M)[:2] if not failed else []
        passed = sum(int(n) for n in re.findall(r"(\d+) passed", text))
        print(f"## {name}: {len(failed)} failed {failed[:5]} {errors} ({passed} passed)", flush=True)
    finally:
        open(path, "w").write(source)
