/// The names that `formula` calls, without the `_xlfn.` of a file.
pub(super) fn called_functions(formula: &str) -> impl Iterator<Item = &str> {
    let mut quote = None;
    formula
        .bytes()
        .enumerate()
        .filter_map(move |(index, byte)| {
            match (quote, byte) {
                (Some(open), _) if open == byte => quote = None,
                (None, b'"' | b'\'') => quote = Some(byte),
                (None, b'(') => return Some(last_name(&formula[..index])),
                _ => {}
            }

            None
        })
}

fn last_name(before: &str) -> &str {
    let called = before.trim_end();
    let is_part = |letter: char| sheetwrite_base::is_in_name(letter) || matches!(letter, '_' | '.');
    let start = called.trim_end_matches(is_part).len();
    let written = &called[start..];
    written.strip_prefix("_xlfn.").unwrap_or(written)
}
