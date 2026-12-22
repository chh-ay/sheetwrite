//! Functions whose results come from a server or another program. Nothing here asks for them, so a
//! cell that calls one keeps the value saved in the file.

const FUNCTIONS: [&str; 8] = [
    "CUBEMEMBER",
    "CUBERANKEDMEMBER",
    "CUBESET",
    "CUBESETCOUNT",
    "CUBEVALUE",
    "DDE",
    "RTD",
    "WEBSERVICE",
];

/// Whether `formula`, in the file's spelling, calls one of them.
pub(super) fn reads_outside_data(formula: &str) -> bool {
    let mut quote = None;
    formula.bytes().enumerate().any(|(index, byte)| {
        match (quote, byte) {
            (Some(open), _) if open == byte => quote = None,
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'(') => return is_outside_function(&formula[..index]),
            _ => {}
        }

        false
    })
}

/// Whether the name at the end of `before` is one of them.
fn is_outside_function(before: &str) -> bool {
    let called = before.trim_end();
    let is_in_name = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '.');
    let start = called.trim_end_matches(is_in_name).len();
    let written = &called[start..];
    let name = written.strip_prefix("_xlfn.").unwrap_or(written);
    FUNCTIONS
        .iter()
        .any(|function| function.eq_ignore_ascii_case(name))
}
