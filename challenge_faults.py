"""Plants one fault at a time in the reader of Excel's data model and says which tests notice it."""
import pathlib, re, subprocess

ROOT = pathlib.Path("crates/xlsx/src/data_model")
FAULTS = [
    ("none", "backup/lz77.rs", "", ""),
    ("unpacked size not checked", "backup/read.rs", "limits.check(u64_from_usize(size), others)?;", "_ = (limits, others);"),
    ("others don't count", "../data_model.rs", "bytes_used += u64_from_usize(file.len());", "bytes_used += 0;"),
    ("match may reach before its block", "backup/lz77.rs", "*from >= start && length", "length"),
    ("long match counts twice", "backup/lz77.rs", ".then(|| long_length.checked_add(LENGTH_MIN))", ".then(|| long_length.checked_add(LENGTH_MIN + 1))"),
    ("rows are not counted", "column_files/segments.rs", "budget.take(row_count, size_of::<i32>())?;", "_ = budget;"),
    ("numbers are not counted", "column_files/dictionary.rs", "budget.take(count, size_of::<i64>())?;", ""),
    ("bytes of texts are not counted", "column_files/dictionary.rs", "budget.take(text.len(), size_of::<u8>())?;", "_ = budget;"),
    ("run past the segment", "column_files/segments.rs", "if run_end > end {", "if run_end > end + 1 {"),
    ("segment may end early", "column_files/segments.rs", "(ids.len() == end).then_some(())", "(ids.len() <= end).then_some(())"),
    ("first id forgotten", "column_files/segments.rs", "first_id.wrapping_add_unsigned(low)", "first_id.max(low.cast_signed())"),
    ("infinite number accepted", "column_files/dictionary.rs", "let is_number = number.is_finite();", "let is_number = !number.is_nan();"),
    ("several character sets read as one", "column_files/dictionary.rs", "has_one_set.then(|| fields.u8())", "(!has_one_set).then(|| fields.u8())"),
    ("calculated column read as stored", "table_store/read.rs", "numbers_rows || self.settings & CALCULATED != 0", "numbers_rows"),
    ("first table version instead of the newest", "../data_model.rs", "*newest = found.max(*newest);", "*newest = found.min(*newest);"),
    ("columns of unequal length accepted", "../data_model.rs", "if column.ids().len() == usize_from_u32(table.row_count) {", "if column.ids().len() >= usize_from_u32(table.row_count.min(1)) {"),
    ("inactive relationship becomes active", "definitions.rs", "is_inactive: !active.contains(&self.id)", "is_inactive: active.is_empty() && !active.contains(&self.id)"),
    ("hidden table not named", "definitions.rs", "leave_out(left_out, LeftOut::HiddenTable);", "_ = left_out;"),
    ("sorting column not named", "definitions.rs", "!column.sort_column.is_empty() && column.sort_column != column.id", "column.sort_column == \"?\""),
    ("descriptions not named", "definitions.rs", "[.., \"Description\"] => LeftOut::Description,", "[.., \"Description\"] => return,"),
    ("roles not named", "definitions.rs", "[.., \"PermissionFileList\"] => LeftOut::Role,", "[.., \"PermissionFileList\"] => return,"),
    ("broken relationship not named", "definitions.rs", "None => leave_out(left_out, LeftOut::BrokenRelationship),", "None => {}"),
    ("column format not named", "definitions.rs", "[\"FormatString\"] if !is_usual_format(text) => {", "[\"FormatString\"] if !is_usual_format(text) && text == \"?\" => {"),
    ("unusual value not named", "definitions.rs", ".filter(|(_, usual)| !is_usual(usual, value))", ".filter(|(_, usual)| !is_usual(usual, value) && value == \"?\")"),
    ("unread statement not named", "definitions/script.rs", "None => leave_out(left_out, unread(statement)),", "None => _ = unread(statement),"),
    ("quote in a query's name", "source_cipher.rs", "name.push('\"');\n        rest = more;", "rest = more;"),
    ("unreadable connection counts as a sheet", "table_sources.rs", "query.map_or(TableSource::Other, TableSource::Query)", "query.map_or(TableSource::Sheet, TableSource::Query)"),
    ("checksum of the archive", "backup/write.rs", "0x04c1_1db7", "0x04c1_1db5"),
    ("files of the archive not counted", "backup/write.rs", "header.field(\"Files\", file_count);", "header.field(\"Files\", file_count + 1);"),
]


def tests(command):
    ran = subprocess.run(command + " 2>&1", shell=True, capture_output=True, text=True)
    failed = sorted(set(re.findall(r"^---- (\S+) stdout", ran.stdout, re.M)))
    errors = re.findall(r"^error(?:\[E\d+\])?: .*", ran.stdout, re.M)
    return sum(map(int, re.findall(r"(\d+) passed", ran.stdout))), failed, errors


for name, file, old, new in FAULTS:
    path = (ROOT / file).resolve()
    before = path.read_text()
    if old:
        if before.count(old) != 1:
            print(f"{name}: NOT PLANTED, found {before.count(old)} times", flush=True)
            continue
        path.write_text(before.replace(old, new))
    try:
        passed, failed, errors = tests("cargo test -q --no-fail-fast -p sheetwrite-xlsx --lib -- --skip challenge_")
        where = "xlsx"
        if not failed and (not errors or not old):
            passed, failed, errors = tests("cargo test -q --no-fail-fast -p sheetwrite-engine --lib -- files::xlsx")
            where = "engine"
    finally:
        path.write_text(before)
    said = f"{len(failed)} noticed it" if failed else "NOBODY noticed it" if not errors else "DID NOT BUILD"
    print(f"{name}: {where}, {passed} passed, {said}: {failed[:4]} {errors[:2] if not failed else ''}", flush=True)
