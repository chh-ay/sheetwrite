//! Two build steps.
//!
//! - Writes wasm-ld's map of the linked engine where `SHEETWRITE_LINK_MAP`
//!   says. The family split (`scripts/engine-families.ts`) reads each data
//!   object's address and size from it, to move the data only one family uses
//!   into that family's module. A link argument from here leaves `RUSTFLAGS`
//!   to the caller.
//! - Writes `signatures.rs` into `OUT_DIR` from the formula contract
//!   inventory: for each built-in function, the argument counts Excel takes
//!   and the arguments where it refuses a value (`src/calc/signatures.rs`).
//!   Formula help reads the same inventory, so typed entry and the engine
//!   refuse the same formulas.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

/// The inventory, from the crate's directory.
const INVENTORY: &str = "../../test/conformance/formula-contract.inventory.json";
/// `max` of a function whose arguments repeat without a limit of their own.
const UNBOUNDED: u8 = u8::MAX;

#[allow(
    clippy::print_stdout,
    clippy::disallowed_macros,
    clippy::disallowed_methods,
    reason = "cargo reads a build script's instructions from its standard output, and the \
              link map's path and the output directory come from the environment"
)]
#[expect(
    clippy::expect_used,
    reason = "a build script fails the build by panicking, and cargo shows the message"
)]
fn main() {
    println!("cargo:rerun-if-env-changed=SHEETWRITE_LINK_MAP");
    if let Ok(path) = std::env::var("SHEETWRITE_LINK_MAP") {
        println!("cargo:rustc-link-arg-cdylib=--Map={path}");
    }

    println!("cargo:rerun-if-changed={INVENTORY}");
    let manifest = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let output = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let text = std::fs::read_to_string(Path::new(&manifest).join(INVENTORY))
        .expect("the formula contract inventory is readable");
    let inventory: Value = serde_json::from_str(&text).expect("the inventory is JSON");
    std::fs::write(
        Path::new(&output).join("signatures.rs"),
        signature_table(&inventory),
    )
    .expect("OUT_DIR is writable");
}

/// The fields of one generated `Signature`, from a signature profile's arguments.
#[expect(
    clippy::expect_used,
    reason = "a build script fails the build by panicking, and cargo shows the message"
)]
fn signature_fields(arguments: &[Value]) -> String {
    let text = |argument: &Value, key: &str| argument[key].as_str().unwrap_or("").to_owned();
    let required = |argument: &Value| argument["required"].as_bool() == Some(true);
    let repeat_index = arguments
        .iter()
        .position(|argument| text(argument, "repeat") != "once");
    let mut min: u32 = 0;
    let mut fixed_references: u32 = 0;
    for (index, argument) in arguments.iter().enumerate() {
        let paired = text(argument, "repeat") == "paired";
        if required(argument) {
            min += if paired { 2 } else { 1 };
        }
        let before_repeat = repeat_index.is_none_or(|repeat| index < repeat);
        if before_repeat && argument["refusesValues"] == Value::Bool(true) {
            fixed_references |= 1 << index;
        }
    }
    let max = if repeat_index.is_some() {
        u32::from(UNBOUNDED)
    } else {
        u32::try_from(arguments.len()).expect("a profile has few arguments")
    };
    let (repeat_from, repeat_width, repeat_references, pairs_offset) = match repeat_index {
        None => (UNBOUNDED.to_string(), 1, 0, "None".to_owned()),
        Some(index) => {
            let repeating = &arguments[index];
            let paired = text(repeating, "repeat") == "paired";
            let references = match &repeating["refusesValues"] {
                Value::Bool(true) if paired => 0b11,
                Value::Bool(true) => 0b01,
                Value::String(first) if first == "first" => 0b01,
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_)
                | Value::Object(_) => 0,
            };
            // Excel needs every pair complete only when nothing optional can
            // take the place of a missing half.
            let others_required = arguments.iter().enumerate().all(|(other, argument)| {
                other == index || (required(argument) && text(argument, "repeat") == "once")
            });
            let offset = if paired && required(repeating) && others_required {
                format!("Some({})", arguments.len() - 1)
            } else {
                "None".to_owned()
            };
            (
                index.to_string(),
                if paired { 2 } else { 1 },
                references,
                offset,
            )
        }
    };
    format!(
        "Signature {{ min: {min}, max: {max}, pairs_offset: {pairs_offset}, fixed_references: {fixed_references}, repeat_from: {repeat_from}, repeat_width: {repeat_width}, repeat_references: {repeat_references} }}"
    )
}

/// `signatures.rs`: every function name of the inventory, aliases included,
/// in the order `registered_name_cmp` sorts them, with its signature.
#[expect(
    clippy::expect_used,
    reason = "a build script fails the build by panicking, and cargo shows the message"
)]
fn signature_table(inventory: &Value) -> String {
    let profiles = &inventory["signatureProfiles"];
    let mut rows: Vec<(String, String)> = Vec::new();
    for function in inventory["functions"]
        .as_array()
        .expect("the inventory lists functions")
    {
        let profile = function["signature"]
            .as_str()
            .expect("a function names its profile");
        let arguments = profiles[profile]["arguments"]
            .as_array()
            .expect("a signature profile lists its arguments");
        let fields = signature_fields(arguments);
        let aliases = function["aliases"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        for written in std::iter::once(&function["canonical"]).chain(aliases) {
            let name = written
                .as_str()
                .expect("a function name is text")
                .to_ascii_uppercase();
            rows.push((name, fields.clone()));
        }
    }
    rows.sort_by(|left, right| {
        left.0
            .len()
            .cmp(&right.0.len())
            .then_with(|| left.0.cmp(&right.0))
    });
    let mut table = String::from(
        "// Generated by build.rs from test/conformance/formula-contract.inventory.json.\n\
         /// Each built-in function name, upper case, sorted as `registered_name_cmp`\n\
         /// orders names, with the arguments Excel takes.\n\
         pub(super) const SIGNATURES: &[(&str, Signature)] = &[\n",
    );
    for (name, fields) in rows {
        writeln!(table, "    ({name:?}, {fields}),").expect("writing to a String");
    }
    table.push_str("];\n");
    table
}
