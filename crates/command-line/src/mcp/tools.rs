//! What each tool takes, and the command line it stands for.

use std::ffi::OsString;
use std::sync::Arc;

use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use sheetwrite_document::{Problem, ProblemCode};

use super::command_run::ProgramCommand;
use super::folders::{FileInFolder, Folders};

/// About 5,000 tokens of an agent's context.
const CELL_BYTES: usize = 20_000;
/// How many changed cells or problems an answer lists. The rest is counted.
const LISTED: usize = 50;

#[derive(Clone, Copy, Debug)]
pub(super) struct Permissions {
    pub(super) may_write: bool,
    pub(super) may_replace: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileInput {
    file: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CellsInput {
    file: String,
    ranges: Vec<String>,
    #[serde(default)]
    formulas: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct EditInput {
    file: String,
    #[serde(default)]
    edits: Vec<Value>,
    save_as: Option<String>,
    #[serde(default)]
    replace_file: bool,
    preview_id: Option<String>,
    #[serde(default)]
    ignore_protection: bool,
}

pub(super) fn tools_for(permissions: Permissions) -> Vec<Tool> {
    let file = json!({
        "type": "string",
        "description": "The .xlsx or .xlsm file, relative to an allowed folder"
    });

    let inspect = tool(
        "inspect_workbook",
        "List the sheets of a workbook with their used range and their number of cells, formulas \
         and errors, and what this program does not read, such as charts.",
        json!({"file": file}),
        &["file"],
    );
    let read = tool(
        "read_cells",
        "Read cells as rows of values, or their formulas. A long answer ends early and names the \
         rest in notShown; ask for that range next. A text that starts with = comes as \
         {\"text\": \"=x\"}, an error as {\"error\": \"#N/A\"}.",
        json!({
            "file": file,
            "ranges": {
                "type": "array",
                "items": {"type": "string"},
                "minItems": 1,
                "description": "Such as [\"Data!A1:C20\", \"'My sheet'!B:B\"]"
            },
            "formulas": {
                "type": "boolean",
                "description": "Give the formula of a cell instead of its result"
            }
        }),
        &["file", "ranges"],
    );
    let check = tool(
        "check_workbook",
        "Find formula errors, circular references and results that are out of date.",
        json!({"file": file}),
        &["file"],
    );
    let read_only = [inspect, read, check].map(|read_tool| {
        read_tool.annotate(ToolAnnotations::new().read_only(true).open_world(false))
    });

    let mut tools = read_only.to_vec();
    tools.push(edit_tool(&file, permissions));
    tools
}

fn edit_tool(file: &Value, permissions: Permissions) -> Tool {
    let mut properties = json!({
        "file": file,
        "edits": {
            "type": "array",
            "description": "Made together or not at all. Without edits the workbook is only \
                            recalculated.",
            "items": {
                "type": "object",
                "properties": {
                    "action": {"enum": ["writeCells", "clearCells"]},
                    "target": {
                        "type": "string",
                        "description": "Such as Data!B2:B10"
                    },
                    "values": {
                        "description": "For writeCells: one value for every cell, or rows of \
                                        values. A string that starts with = is a formula and \
                                        moves along as if filled; {\"text\": \"=x\"} is a text; \
                                        null empties a cell."
                    }
                },
                "required": ["action", "target"]
            }
        },
        "ignoreProtection": {
            "type": "boolean",
            "description": "Edit a protected sheet; only if the user agrees"
        }
    });

    let mut description = "Write or clear cells and recalculate. Shows each changed cell and \
                           result before and after."
        .to_owned();
    let annotations = if permissions.may_write {
        description.push_str(
            " Nothing is saved without saveAs or replaceFile. To save, first call without them, \
             check the answer, and then repeat the call with its previewId.",
        );
        properties["saveAs"] = json!({
            "type": "string",
            "description": "Save the changed workbook as this new file, with the same ending"
        });
        properties["previewId"] = json!({
            "type": "string",
            "description": "From the call that showed these same edits; needed to save"
        });
        if permissions.may_replace {
            properties["replaceFile"] = json!({
                "type": "boolean",
                "description": "Save the changed workbook in its own file"
            });
        }

        ToolAnnotations::new()
            .read_only(false)
            .destructive(permissions.may_replace)
    } else {
        description.push_str(" Nothing is saved: the user started this server without writing.");
        ToolAnnotations::new().read_only(true)
    };

    tool("edit_workbook", &description, properties, &["file"])
        .annotate(annotations.open_world(false))
}

fn tool(name: &'static str, description: &str, properties: Value, required: &[&str]) -> Tool {
    let mut schema = JsonObject::new();
    schema.insert("type".to_owned(), json!("object"));
    schema.insert("properties".to_owned(), properties);
    schema.insert("required".to_owned(), json!(required));
    schema.insert("additionalProperties".to_owned(), json!(false));
    Tool::new(name, description.to_owned(), Arc::new(schema))
}

/// `None` for a tool that doesn't exist.
pub(super) fn command_of(
    tool_name: &str,
    arguments: JsonObject,
    folders: &Folders,
    permissions: Permissions,
) -> Option<Result<ProgramCommand, Problem>> {
    Some(match tool_name {
        "inspect_workbook" => read(arguments).and_then(|FileInput { file }| {
            let source = folders.existing(&file)?;
            Ok(command("inspect", &[], &source, &[]))
        }),
        "read_cells" => read(arguments).and_then(|asked| read_cells(&asked, folders)),
        "check_workbook" => read(arguments).and_then(|FileInput { file }| {
            let source = folders.existing(&file)?;
            let options = ["--limit".into(), LISTED.to_string().into()];
            Ok(command("validate", &options, &source, &[]))
        }),
        "edit_workbook" => {
            read(arguments).and_then(|asked| edit_workbook(asked, folders, permissions))
        }
        _ => return None,
    })
}

fn read<T: DeserializeOwned>(arguments: JsonObject) -> Result<T, Problem> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| {
        let message = format!("The arguments can't be read: {error}.");
        Problem::new(ProblemCode::InvalidEdit, message).with_hint("Correct them and call again.")
    })
}

fn read_cells(asked: &CellsInput, folders: &Folders) -> Result<ProgramCommand, Problem> {
    let source = folders.existing(&asked.file)?;
    if asked.ranges.is_empty() {
        let message = "ranges is empty.";
        return Err(Problem::new(ProblemCode::InvalidAddress, message));
    }

    let mut options: Vec<OsString> = vec!["--max-bytes".into(), CELL_BYTES.to_string().into()];
    if asked.formulas {
        options.push("--formulas".into());
    }
    Ok(command("inspect", &options, &source, &asked.ranges))
}

fn edit_workbook(
    asked: EditInput,
    folders: &Folders,
    permissions: Permissions,
) -> Result<ProgramCommand, Problem> {
    let source = folders.existing(&asked.file)?;
    let mut options: Vec<OsString> = vec!["--limit".into(), LISTED.to_string().into()];

    let wants_to_save = asked.save_as.is_some() || asked.replace_file;
    if wants_to_save {
        let is_allowed = permissions.may_write && (!asked.replace_file || permissions.may_replace);
        if !is_allowed {
            let message = "The user started this server without the permission to save like this.";
            let hint = "Show the preview to the user, or save as a new file if that is allowed.";
            return Err(Problem::new(ProblemCode::Protected, message).with_hint(hint));
        }

        let preview_id = asked.preview_id.ok_or_else(|| {
            let message = "Saving needs the previewId of a call with the same edits.";
            Problem::new(ProblemCode::InvalidEdit, message)
                .with_hint("Call without saveAs and replaceFile first, and check the answer.")
        })?;
        options.extend(["--preview-id".into(), preview_id.into()]);
    }

    if let Some(new_name) = &asked.save_as {
        let output = folders.new_file(new_name)?;
        options.extend(["--output".into(), output.path().into_os_string()]);
    }
    if asked.replace_file {
        options.push("--in-place".into());
    }

    if asked.edits.is_empty() {
        return Ok(command("recalc", &options, &source, &[]));
    }

    if asked.ignore_protection {
        options.push("--ignore-protection".into());
    }
    options.extend(["--edits".into(), "-".into()]);
    Ok(ProgramCommand {
        input: Value::Array(asked.edits).to_string(),
        ..command("edit", &options, &source, &[])
    })
}

/// The file and the ranges come after `--`, so that none can pass for an option.
fn command(
    name: &str,
    options: &[OsString],
    source: &FileInFolder,
    ranges: &[String],
) -> ProgramCommand {
    let mut arguments: Vec<OsString> = vec![name.into(), "--json".into()];
    arguments.extend_from_slice(options);
    arguments.extend(["--".into(), source.name.clone().into_os_string()]);
    arguments.extend(ranges.iter().map(OsString::from));

    ProgramCommand {
        folder: source.folder.clone(),
        arguments,
        input: String::new(),
    }
}
