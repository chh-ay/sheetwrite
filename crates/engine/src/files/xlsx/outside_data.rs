//! Functions whose results come from a server or another program. Nothing here asks for them, so a
//! cell that calls one keeps the value saved in the file.

use super::called_functions::called_functions;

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
    called_functions(formula).any(|name| {
        let mut functions = FUNCTIONS.iter();
        functions.any(|function| function.eq_ignore_ascii_case(name))
    })
}
