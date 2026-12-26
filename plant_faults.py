"""Plants one fault at a time in the undo of edits and names the tests that notice it."""

import pathlib
import re
import subprocess

DOCUMENT = pathlib.Path("crates/document/src")
APPLY = DOCUMENT / "edits/apply_undo.rs"
STEP = DOCUMENT / "undo_step.rs"
UNDO = DOCUMENT / "undo_step/undo.rs"

FAULTS = [
    ("a formula that somebody moved is still repaired", STEP,
     "        taken_along.extend(self.leave_out_moved_formulas(moved)?);\n",
     "        taken_along.extend(Vec::<SheetArea>::new());\n"),
    ("cells that somebody took along aren't named", STEP,
     "        self.name_after_undo(taken_along);\n        Ok(earlier)",
     "        self.name_after_undo(Vec::new());\n        Ok(earlier)"),
    ("a formula that stays out takes its format along", STEP,
     "            if written.parts().has_content() {\n                let rest",
     "            if written.parts().has_content() || written.parts().has_styles() {\n                let rest"),
    ("a merge that doesn't come back isn't named", APPLY,
     "            all.covered.extend(after);", "            all.covered.extend(Vec::new());"),
    ("a merge is only looked for on its old sheet", APPLY,
     "            scope: ObjectScope::Sheet(own.sheet_id.clone()),",
     "            scope: if own.area.first() == own.area.last() { ObjectScope::Sheet(own.sheet_id.clone()) } else { key.scope.clone() },"),
    ("an older merge can get lost", APPLY,
     "            all.held_by.extend(before);", "            all.held_by.extend(before.into_iter().take(0));"),
    ("a cell counts at each of its writes", UNDO,
     "later.on_sheet(cells.sheet_id()).collect();",
     "later.on_sheet(cells.sheet_id()).take(0).collect();"),
    ("formats don't count as a change", UNDO,
     "[BlockParts::has_content, BlockParts::has_styles]",
     "[BlockParts::has_content, BlockParts::has_content]"),
    ("named places follow somebody's lines as they are now", STEP,
     "                self.left_behind.follow_lines(on, &[edit]);",
     "                self.left_behind.follow_lines(on, &[edit, edit]);"),
]

TESTS = [
    "nice", "cargo", "test", "--no-fail-fast", "-p", "sheetwrite-document", "-p",
    "sheetwrite-engine", "--lib", "--", "workbook::", "undo", "--skip", "probe_",
]


def failing_tests() -> str:
    run = subprocess.run(TESTS, capture_output=True, text=True, check=False)
    output = run.stdout + run.stderr
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", output, re.MULTILINE)))
    if failed:
        return ", ".join(name.rsplit("::", 1)[-1] for name in failed)
    if run.returncode != 0:
        errors = [line for line in output.splitlines() if line.startswith("error")]
        return "DOES NOT RUN: " + "; ".join(errors[:3])
    return "NOBODY NOTICED"


print("without a fault:", failing_tests(), flush=True)
for name, path, right, wrong in FAULTS:
    original = path.read_text()
    if original.count(right) != 1:
        print(f"{name}: found {original.count(right)} times, not planted", flush=True)
        continue
    path.write_text(original.replace(right, wrong))
    try:
        print(f"{name}: {failing_tests()}", flush=True)
    finally:
        path.write_text(original)
