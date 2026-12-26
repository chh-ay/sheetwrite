"""Plants one fault at a time in calculation.rs and names the tests that notice it."""

import pathlib
import re
import subprocess

CALCULATION = pathlib.Path("crates/command-line/src/calculation.rs")

FAULTS = [
    ("RANDARRAY isn't a clock function",
     '["NOW", "TODAY", "RAND", "RANDBETWEEN", "RANDARRAY"]',
     '["NOW", "TODAY", "RAND", "RANDBETWEEN", "RANDBETWEEN"]'),
    ("only the cells of the file are followed",
     "let areas = [self.saved_area, self.area];",
     "let areas = [self.saved_area, self.saved_area];"),
    ("only the cells of now are followed",
     "let areas = [self.saved_area, self.area];",
     "let areas = [self.area, self.area];"),
    ("a doubtful cell also holds what the edit reaches",
     "let is_held = follows_clock && is_doubtful && !is_reached;",
     "let is_held = follows_clock && is_doubtful && (!is_reached || is_reached);"),
    ("a circle doesn't count as kept",
     "(formula.kind == ResultKind::Circular || !is_renewed)",
     "(formula.kind == ResultKind::NeverSaved || !is_renewed)"),
    ("clock formulas count as changed by the edit",
     "was.is_changed && !clock.contains(&formula.place())",
     "was.is_changed || clock.contains(&formula.place())"),
]

TESTS = ["cargo", "test", "--no-fail-fast", "-p", "sheetwrite-command-line", "--test", "edits"]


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


original = CALCULATION.read_text()
print("without a fault:", failing_tests(), flush=True)
for name, right, wrong in FAULTS:
    if original.count(right) != 1:
        print(f"{name}: found {original.count(right)} times, not planted", flush=True)
        continue
    CALCULATION.write_text(original.replace(right, wrong))
    try:
        print(f"{name}: {failing_tests()}", flush=True)
    finally:
        CALCULATION.write_text(original)
