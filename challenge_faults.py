"""Plants one fault at a time and says which tests notice it."""
import pathlib, re, subprocess

CRATES = pathlib.Path("crates")
OPENED = "command-line/src/opened_workbook.rs"
READ = "xlsx/src/sheet_settings/protection.rs"
FAULTS = [
    ("none", OPENED, "", ""),
    ("later column may open", OPENED, "if !(can_open && before.is_some_and(&is_locked)) {", "if !(can_open && before.is_some_and(&is_locked) && false) {"),
    ("one unlock opens all", OPENED, "    Ok(())\n}\n\nfn check_password", "    if !names.is_empty() {\n        for sheet in &mut workbook.sheets {\n            sheet.protection = None;\n        }\n    }\n    Ok(())\n}\n\nfn check_password"),
    ("a wrong password opens", OPENED, ".map_err(|problem| Failure::new(ExitStatus::Refused, vec![problem]))?;", ".map_err(|problem| Failure::new(ExitStatus::Refused, vec![problem])).ok();"),
    ("plain format not set", "command-line/src/calculation.rs", "store.set_plain(plain.clone());", "let _ = plain;"),
    ("plain blanks forgotten", "command-line/src/workbook_file.rs", "cells.chain(plain.map(", "cells.chain(plain.take(0).map("),
    ("far locks forgotten", "command-line/src/sheet_size.rs", "(sheet.protection.is_some() || is_typed(at))", "is_typed(at)"),
    ("far typed text forgotten", "command-line/src/sheet_size.rs", "(sheet.protection.is_some() || is_typed(at))", "sheet.protection.is_some()"),
    ("row formats not asked", "command-line/src/edit.rs", "sheet.protection.is_some() && sheet.has_row_formats", "sheet.protection.is_some() && sheet.has_row_formats && false"),
    ("line end stays in password", "command-line/src/edit.rs", "let line = text.strip_suffix('\\n').unwrap_or(text);", "let line = text;"),
    ("rounds in the other byte order", "document/src/password_attempt.rs", "round.to_le_bytes()", "round.to_be_bytes()"),
    ("no salt is fine", "document/src/password_attempt.rs", "salted.is_empty() || ", ""),
    ("second protection's password lost", READ, "first.password.take().or(second.password)", "first.password.take()"),
    ("last protection counts", READ, "Some(stricter_protection(first, second))", "{ let _ = stricter_protection; drop(first); Some(second) }"),
    ("damaged sheet flag opens", READ, "is_protected.is_none_or(|flag| is_flag_off(flag.bytes()))", "is_protected.is_none_or(|flag| !matches!(flag.bytes(), b\"1\" | b\"true\"))"),
    ("damaged row flag ignored", "xlsx/src/rows.rs", "!is_flag_off(flag.bytes())", "!is_flag_off(flag.bytes()) && crate::number::parse_flag(flag.bytes())"),
]

for name, file, old, new in FAULTS:
    path = CRATES / file
    before = path.read_text()
    if old:
        assert before.count(old) == 1, (name, before.count(old))
        path.write_text(before.replace(old, new))
    try:
        ran = subprocess.run(
            "cargo test -q --no-fail-fast -p sheetwrite-command-line -p sheetwrite-document -p sheetwrite-xlsx 2>&1",
            shell=True, capture_output=True, text=True)
    finally:
        path.write_text(before)
    failed = sorted(set(re.findall(r"^---- (\S+) stdout", ran.stdout, re.M)))
    error = re.findall(r"^error(?:\[E\d+\])?: .*", ran.stdout, re.M) if not failed else []
    passed = sum(map(int, re.findall(r"(\d+) passed", ran.stdout)))
    print(f"{name}: {passed} passed, {len(failed)} noticed it: {failed[:4]} {error[:2]}", flush=True)
