use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::moment::Moment;

/// Inspect, check and recalculate Excel workbooks. No command changes a file.
///
/// Exit codes: 0 done; 1 done, and validate found something; 2 wrong arguments; 3 the file can't be
/// read; 4 refused, because the result could be wrong.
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
    /// Show which results a recalculation would change
    Recalc(CalculationArguments),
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
