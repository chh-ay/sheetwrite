"""Plants one fault at a time and names the tests that notice it."""

import pathlib
import re
import subprocess

EDITS = pathlib.Path("crates/document/src/edits")
MERGE = EDITS / "merge_plan.rs"
OBJECTS = EDITS / "object_plan.rs"
ALLOWED = EDITS / "allowed_change.rs"
CLOSED = EDITS / "closed_cells.rs"
PLAN = EDITS / "plan.rs"
HELD = pathlib.Path("crates/engine/src/store/edits/held_cells.rs")

FAULTS = [
    ("a note in the corner doesn't count", MERGE,
     "let kept = if corner_notes.is_empty() {",
     "let kept = if corner_notes.len() < 99 {"),
    ("a merge grows only once", MERGE,
     "            if grown == area {",
     "            if grown == area || area != named {"),
    ("a link over covered cells keeps the corner", MERGE,
     "                !is_covered\n", "                !is_covered || covered.len() < 99\n"),
    ("whole lines aren't cut to the stored cells", MERGE,
     "without_unused_lines(merged.area(), target.sheet.stored)",
     "without_unused_lines(merged.area(), target.sheet.whole)"),
    ("a second rule doesn't take the cells", OBJECTS,
     "        if is_rule {", "        if is_rule && open.len() > 99 {"),
    ("a rule loses its own cells", OBJECTS,
     "|other| other.id() == id)?", "|other| other.id() == id && open.len() > 99)?"),
    ("an object may start outside the sheet", OBJECTS,
     "        if !own.whole.contains(area.first()) {",
     "        if !own.whole.contains(area.first()) && area.first() != area.first() {"),
    ("a range without a permission closes nothing", CLOSED,
     "    permission.is_none_or(|needed| is_missing(needed, workbook, asked))",
     "    permission.is_some_and(|needed| is_missing(needed, workbook, asked))"),
    ("merging is allowed on a protected sheet", ALLOWED,
     "Some(SheetAction::MergeCells)", "None"),
    ("rules are allowed on a protected sheet", ALLOWED,
     "Some(SheetAction::SetValidationRules)", "None"),
    ("notes are allowed on a protected sheet", ALLOWED,
     "Some(LocksOfObject::Sheet(SheetAction::EditObjects))", "Some(LocksOfObject::None)"),
    ("only the cells after the edit are asked", ALLOWED,
     "        areas.append(&mut after);\n", "        areas = after;\n"),
    ("a range's permission isn't needed", CLOSED,
     "    if !is_missing(needed, workbook, asked) {",
     "    if !is_missing(needed, workbook, asked) || !needed.as_str().is_empty() {"),
    ("one area off the sheet holds the insert", HELD,
     ".copied().all(is_there))", ".copied().any(is_there))"),
    ("cleared content keeps its link", PLAN,
     "self.take_cells(&open, ObjectType::Link, |_| false)?",
     "self.take_cells(&open, ObjectType::Link, |_| true)?"),
    ("cleared formats keep the conditional ones", PLAN,
     "self.take_cells(&open, ObjectType::ConditionalFormat, |_| false)?",
     "self.take_cells(&open, ObjectType::ConditionalFormat, |_| true)?"),
]

TESTS = [
    "cargo", "test", "--no-fail-fast", "-p", "sheetwrite-document", "-p", "sheetwrite-engine",
    "--lib", "--", "--skip", "object_probes",
]


def failing_tests() -> str:
    run = subprocess.run(TESTS, capture_output=True, text=True, check=False)
    output = run.stdout + run.stderr
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", output, re.MULTILINE)))
    if failed:
        return ", ".join(failed)
    if run.returncode != 0:
        errors = [line for line in output.splitlines() if line.startswith("error")]
        return "DOES NOT RUN: " + "; ".join(errors[:3])
    return "NOBODY NOTICED"


print("without a fault:", failing_tests(), flush=True)
for name, path, right, wrong in FAULTS:
    original = path.read_text()
    found = original.count(right)
    if found != 1:
        print(f"{name}: found {found} times, not planted", flush=True)
        continue
    path.write_text(original.replace(right, wrong))
    try:
        print(f"{name}: {failing_tests()}", flush=True)
    finally:
        path.write_text(original)
