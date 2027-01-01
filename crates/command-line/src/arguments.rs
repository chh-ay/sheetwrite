use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::moment::Moment;

/// Inspect, check, recalculate and edit Excel workbooks. No command changes a file unless
/// --in-place asks for it.
///
/// Exit codes: 0 done; 1 done, and validate found something; 2 wrong arguments; 3 the file can't be
/// read or written; 4 refused, because the result could be wrong or something would be lost.
#[derive(Debug, Parser)]
#[command(name = "sheetwrite", version)]
pub(crate) struct Arguments {
    /// Print one JSON object instead of text
    #[arg(long, global = true)]
    pub(crate) json: bool,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Show the sheets of a workbook, or the cells of some ranges
    Inspect(InspectArguments),
    /// Find formula errors, circular references and results that are out of date
    Validate(CalculationArguments),
    /// Show which results a recalculation changes, and save them if asked to
    Recalc(RecalculationArguments),
    /// Write and clear cells, and recalculate
    ///
    /// Without --output or --in-place it only shows what would change.
    Edit(EditArguments),
}

#[derive(Debug, Args)]
pub(crate) struct FileArguments {
    /// The .xlsx or .xlsm file
    pub(crate) file: PathBuf,

    /// Read the file even if it unpacks to more than 512 MB or looks like a ZIP bomb
    #[arg(long)]
    pub(crate) trust_file: bool,
}

#[derive(Debug, Args)]
pub(crate) struct InspectArguments {
    #[command(flatten)]
    pub(crate) source: FileArguments,

    /// Cells to show, such as "Data!A1:C20" or "'My sheet'!B:B"
    pub(crate) ranges: Vec<String>,

    /// Show formulas instead of their results
    #[arg(long, requires = "ranges")]
    pub(crate) formulas: bool,
}

#[derive(Debug, Args)]
pub(crate) struct RecalculationArguments {
    #[command(flatten)]
    pub(crate) calculation: CalculationArguments,

    #[command(flatten)]
    pub(crate) save: SaveArguments,
}

#[derive(Debug, Args)]
pub(crate) struct EditArguments {
    #[command(flatten)]
    pub(crate) calculation: CalculationArguments,

    /// A JSON file with a list such as [{"action": "writeCells", "target": "Data!B2", "values": 5}],
    /// where a formula is {"formula": "=A2*2"}, or - for standard input
    #[arg(long, value_name = "FILE")]
    pub(crate) edits: PathBuf,

    /// Edit the locked cells of this protected sheet too; the saved file stays protected
    #[arg(long, value_name = "SHEET")]
    pub(crate) unlock: Vec<String>,

    /// A file with the password of the sheets to unlock, or - for standard input
    #[arg(long, value_name = "FILE", requires = "unlock")]
    pub(crate) password_file: Option<PathBuf>,

    #[command(flatten)]
    pub(crate) save: SaveArguments,
}

#[derive(Debug, Args)]
pub(crate) struct SaveArguments {
    /// Save the workbook as a new file
    #[arg(long, value_name = "FILE", conflicts_with = "in_place")]
    pub(crate) output: Option<PathBuf>,

    /// Save the workbook in its own file
    #[arg(long)]
    pub(crate) in_place: bool,
}

#[derive(Debug, Args)]
pub(crate) struct CalculationArguments {
    #[command(flatten)]
    pub(crate) source: FileArguments,

    /// The local time that NOW and TODAY give, such as 2026-12-31T09:00; the machine's by default
    #[arg(long, value_name = "TIME")]
    pub(crate) now: Option<Moment>,

    /// The start of the random numbers; the same seed gives the same numbers
    #[arg(long, default_value_t = 0)]
    pub(crate) seed: u64,

    /// How many entries to list; the rest is counted
    #[arg(long, value_name = "COUNT", default_value_t = 100)]
    pub(crate) limit: usize,
}
