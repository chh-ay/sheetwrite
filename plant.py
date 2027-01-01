"""Faults planted one at a time in conditional formats and steps of queries. Not for develop."""

import re
import subprocess

C = "crates/engine/src/window/conditional.rs"
M = "crates/engine/src/window/made_rules.rs"
R = "crates/engine/src/window/rules.rs"
W = "crates/engine/src/window.rs"
V = "crates/engine/src/eval/criteria/counted_values.rs"
B = "crates/document/src/record/by_id.rs"

# name, file, old text, new text, which occurrence
FAULTS = [
    ("rules by id, not priority", M, "formats.sort_by_key(|format| format.priority.get());", "formats.sort_by_key(|_| 0);", 0),
    ("statistics kept after a new rule", R, "        values_changed();\n", "", 0),
    ("rules never read again", R, ".filter(|known| known.revision == revision)", ".filter(|known| known.revision == revision || true)", 0),
    ("below average as above", C, "low: average.is_below,", "low: false,", 0),
    ("average itself never counts", C, "or_equal: average.includes_average,", "or_equal: false,", 0),
    ("blank cells never equal an empty text", C, "found.has_blank = visited_count < cell_count;", "found.has_blank = visited_count > cell_count;", 0),
    ("unloaded cells count as blank", W, "visit(Shown::NotLoaded);", "", 0),
    ("errors don't count", V, "Value::Error(error) => self.errors[error.slot()],", "Value::Error(error) => self.errors[error.slot()].min(0),", 0),
    ("a long text counts", V, "if is_long_text(text) {", "if is_long_text(text) && text.is_empty() {", 0),
    ("no blanks leaves errors out", M, "=IFERROR(LEN(TRIM({0}))>0,TRUE)", "=LEN(TRIM({0}))>0", 0),
    ("steps: a removed one comes back", B, "Some(EntryChange::Changes) => index.place(entry.key()).is_some(),", "Some(EntryChange::Changes) => index.place(entry.key()).is_some() || true,", 0),
    ("steps: what others changed is lost", B, ".filter(|entry| keys.change_of(entry.key()).is_none());", ".filter(|entry| keys.change_of(entry.key()).is_none() && index.place(entry.key()).is_none());", 0),
]


def tests():
    command = ["cargo", "test", "-p", "sheetwrite-document", "-p", "sheetwrite-engine", "--lib", "--no-fail-fast", "--", "window", "conditional", "format", "by_id", "saved_query", "quer", "workbook", "patch", "--skip", "probes"]
    done = subprocess.run(command, capture_output=True, text=True)
    return done.stdout + done.stderr


whole = tests()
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
        output = tests()
    finally:
        with open(file, "w") as target:
            target.write(text)
    failed = sorted(set(re.findall(r"^test (\S+) (?:- should panic )?\.\.\. FAILED", output, re.M)))
    passed = sum(int(count) for count in re.findall(r"(\d+) passed", output))
    errors = re.findall(r"^error(?:\[E\d+\])?: (?!test failed|\d+ target).*", output, re.M)[:2]
    short = [test.split("::")[-1] for test in failed]
    print(f"## {name}: {len(failed)} failed of {passed + len(failed)} {short[:4]} {errors}", flush=True)
