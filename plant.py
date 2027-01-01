"""A reader's probes, and faults planted one at a time. Not for develop."""

import re
import subprocess

Q = "crates/document/src/edits/plan/query_result.rs"
D = "crates/document/src/document.rs"
O = "crates/document/src/edits/object_plan.rs"
N = "crates/document/src/table/column_numbers.rs"
I = "crates/document/src/column_id.rs"
T = "crates/document/src/table.rs"
S = "crates/engine/src/store/edits/structural_changes.rs"
C = "crates/engine/src/store/edits/structural_changes/sorts_and_cuts.rs"
E = "crates/engine/src/store/objects.rs"
BACK = ("MadeBy::TakingBack", "MadeBy::Undo")

# name, file, old text, new text, which occurrence
FAULTS = [
    # Left from the run at 68f2e4b7b.
    ("locks not asked", Q, "self.ask_locks(&whole);", "let _ = &whole;", 0),
    ("first table: cells not loaded aren't asked", Q, "self.check_loaded(&target, &target.sheet_area(area))?;", "", 0),
    ("own formula also over the result", Q, "if fitted.places.contains(&position) {", "if fitted.places.len() > usize::MAX - 1 {", 0),
    ("numbered header may meet an own one", Q, "of_result.chain(own.iter().cloned()).collect()", "of_result.collect()", 0),
    ("numbered header may meet one of the result", Q, "of_result.chain(own.iter().cloned()).collect()", "own.iter().cloned().collect()", 0),
    ("names twice allowed", Q, "!keys.insert(name_key(name.as_str()))", "!keys.insert(name_key(name.as_str())) && name.as_str().is_empty()", 0),
    ("a formula in the result allowed", Q, "cells.formula_count() > 0", "cells.formula_count() > 1_000_000", 0),
    ("setObject may change the query's columns", O, "query.names_other_columns(old_query)", "query.names_other_columns(old_query) && query.steps.as_slice().len() > 1_000", 0),
    ("columns found by header, not by id", Q, "if output.columns.is_none() {", "if output.columns.is_none() || names.len() < usize::MAX {", 0),
    ("rows come in before the first one", Q, "rows(data.last(), count)", "rows(data.first(), count)", 0),
    # Who gives out column numbers.
    ("numbers: changes may lower them", D, "            self.keep_numbers(key, change, made_by);\n", "            let _ = (key, change, made_by);\n", 0),
    ("numbers: a move may lower them (asked before)", D, "            self.keep_numbers(&key, &mut after, moved.maker());\n", "            let _ = &mut after;\n", 0),
    ("numbers: taking back keeps them up", D, "if made_by == MadeBy::TakingBack {", "if made_by == MadeBy::TakingBack && false {", 0),
    ("numbers: also an undo lowers them", D, "if made_by == MadeBy::TakingBack {", "if matches!(made_by, MadeBy::TakingBack | MadeBy::Undo) {", 0),
    ("numbers: new ones go by the count alone", N, "highest.max(count)", "count.max(highest.min(0))", 0),
    ("numbers: what was before is forgotten", N, ".max(before.and_then(Self::highest_number));", ".max(before.and_then(|_| None));", 0),
    ("numbers: a new table forgets the known ones", T, "            last_removed_number: known.last_removed_number,\n", "            last_removed_number: None,\n", 0),
    ("numbers: the limit is higher", I, "1..=1_000_000_000", "1..=4_000_000_000", 0),
    ("taking back: a move as an undo", S, *BACK, 0),
    ("taking back: objects as an undo", S, *BACK, 1),
    ("taking back: a sort as an undo", C, *BACK, 0),
    ("taking back: refused tabs as an undo", E, *BACK, 0),
    ("taking back: refused formulas as an undo", E, *BACK, 1),
    # What a refresh may touch beside the table.
    ("beside: no room is made behind the table", Q, "self.insert_or_delete(&room, LinesEdit::insert(None))?;", "let _ = &room;", 0),
    ("beside: room only in the table's rows", Q, "self.insert_or_delete(&room, LinesEdit::insert(None))?;", "let _ = &room; self.insert_or_delete(&behind, to_right)?;", 0),
    ("beside: one more column moves back", Q, "&(width..width + inside))?;", "&(width..width + inside + 1))?;", 0),
    ("beside: the table isn't back at its first cell", Q, ".resized(table.area.with_lines(columns), &[])", ".resized(now.area, &[])", 0),
    ("beside: a full place is taken for the first table", Q, "if !self.workbook.has_nothing(&target.sheet_area(area)) {", "if !self.workbook.has_nothing(&target.sheet_area(area)) && area.first().row.index() > 1_000 {", 0),
    ("one place twice: written over own columns", Q, "places: places_of_result,", "places: (0..shown.len()).collect(),", 0),
]


def tests(extra):
    command = ["cargo", "test", "-p", "sheetwrite-document", "-p", "sheetwrite-engine", "--lib", "--no-fail-fast", "--", *extra]
    done = subprocess.run(command, capture_output=True, text=True)
    return done.stdout + done.stderr


print(subprocess.run(["git", "status", "--short"], capture_output=True, text=True).stdout, flush=True)
probes = subprocess.run(["cargo", "test", "-p", "sheetwrite-engine", "--lib", "probes", "--", "--nocapture", "--test-threads=1"], capture_output=True, text=True)
print(probes.stdout + probes.stderr, flush=True)
whole = tests(["--skip", "probes"])
print("== without a fault:", re.findall(r"^test result:.*", whole, re.M), re.findall(r"^error.*", whole, re.M)[:3], flush=True)

for name, file, old, new, which in FAULTS:
    with open(file) as source:
        text = source.read()
    parts = text.split(old)
    if len(parts) <= which + 1:
        print(f"## {name}: NOT PLANTED", flush=True)
        continue
    try:
        with open(file, "w") as target:
            target.write(old.join(parts[: which + 1]) + new + old.join(parts[which + 1 :]))
        output = tests(["--skip", "probes"])
    finally:
        with open(file, "w") as target:
            target.write(text)
    failed = sorted(set(re.findall(r"^test (\S+) (?:- should panic )?\.\.\. FAILED", output, re.M)))
    passed = sum(int(count) for count in re.findall(r"(\d+) passed", output))
    errors = re.findall(r"^error(?:\[E\d+\])?: (?!test failed|\d+ target).*", output, re.M)[:2]
    short = [test.split("::")[-1] for test in failed]
    print(f"## {name}: {len(failed)} failed of {passed + len(failed)} {short[:4]} {errors}", flush=True)
