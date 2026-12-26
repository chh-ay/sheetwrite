//! Pivots in a file. A pivot has two parts: its table hangs off a sheet and names fields by their
//! place in its cache, and the cache names the source and lists the items (ECMA-376 Part 1,
//! 18.10). A pivot over a data model isn't read here yet.

mod cache;
mod grouped_items;
mod obstacle;
mod read;
mod table;

use std::io::{Read, Seek};

use sheetwrite_base::Area;
use sheetwrite_document::{
    FormatCode, ObjectId, PivotAggregation, PivotDatePart, PivotRankUnit, SheetId,
};

use self::cache::FileCache;
pub use self::obstacle::PivotObstacle;
use self::read::read_pivot;
pub use self::read::{PivotSources, ReadPivot};
use self::table::FileTable;
use crate::error::{Error, ErrorKind, Result};
use crate::file_words::file_words;
use crate::package::PackageReader;

/// A pivot of a file, or what the file says of one that can't be read.
#[derive(Debug)]
pub enum FilePivot {
    Read(Box<ReadPivot>),
    NotRead(UnreadPivot),
}

/// Its cells keep the values that the file has. Nothing calculates them again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadPivot {
    pub obstacle: PivotObstacle,
    /// Empty when the file doesn't say it.
    pub name: String,
    /// Where it stands, without its report filters.
    pub area: Option<Area>,
    /// Its table in the file.
    pub part: String,
}

pub(crate) fn read_file_pivot<F: Read + Seek>(
    package: &mut PackageReader<F>,
    (table_part, cache_part): (&str, Option<&str>),
    start: (&SheetId, ObjectId),
    sources: PivotSources<'_>,
    number_format: impl Fn(u32) -> Option<FormatCode>,
) -> Result<FilePivot> {
    let unread = |obstacle, table: Option<FileTable>| {
        let FileTable { name, body, .. } = table.unwrap_or_default();
        FilePivot::NotRead(UnreadPivot {
            obstacle,
            name,
            area: body,
            part: table_part.to_owned(),
        })
    };

    let mut table_xml = package.xml(table_part)?;
    let Some(table) = unless_malformed(FileTable::read(&mut table_xml))? else {
        return Ok(unread(PivotObstacle::Unreadable, None));
    };
    let Some(known_part) = cache_part else {
        return Ok(unread(PivotObstacle::NoCache, Some(table)));
    };
    let mut cache_xml = package.xml(known_part)?;
    let Some(cache) = unless_malformed(FileCache::read(&mut cache_xml))? else {
        return Ok(unread(PivotObstacle::Unreadable, Some(table)));
    };

    Ok(
        match read_pivot((&table, &cache), start, sources, number_format) {
            Ok(pivot) => FilePivot::Read(Box::new(pivot)),
            Err(obstacle) => unread(obstacle, Some(table)),
        },
    )
}

/// A broken part costs only its own pivot. Any other error ends the whole reading.
fn unless_malformed<T>(read: Result<T>) -> Result<Option<T>> {
    match read {
        Ok(part) => Ok(Some(part)),
        Err(error) if is_malformed(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_malformed(error: &Error) -> bool {
    matches!(error.kind(), ErrorKind::Xml(_))
}

/// Every summary that a pivot over cells can have in a file, with its word. Excel counts distinct
/// values only over a data model.
const SUMMARIES: [(PivotAggregation, &str); 11] = [
    (PivotAggregation::Sum, "sum"),
    (PivotAggregation::Count, "count"),
    (PivotAggregation::CountNumbers, "countNums"),
    (PivotAggregation::Average, "average"),
    (PivotAggregation::Min, "min"),
    (PivotAggregation::Max, "max"),
    (PivotAggregation::Product, "product"),
    (PivotAggregation::StandardDeviation, "stdDev"),
    (PivotAggregation::PopulationStandardDeviation, "stdDevp"),
    (PivotAggregation::Variance, "var"),
    (PivotAggregation::PopulationVariance, "varp"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortType {
    Manual,
    Ascending,
    Descending,
}

/// Excel's Show Values As. The last six came with Excel 2010, in an element of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShownAsType {
    Normal,
    Difference,
    Percent,
    PercentDifference,
    RunningTotal,
    PercentOfRow,
    PercentOfColumn,
    PercentOfTotal,
    Index,
    PercentOfParentRow,
    PercentOfParentColumn,
    PercentOfParent,
    PercentOfRunningTotal,
    RankAscending,
    RankDescending,
}

/// How a filter compares the labels of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LabelTest {
    Equal,
    NotEqual,
    StartsWith,
    NotStartsWith,
    EndsWith,
    NotEndsWith,
    Contains,
    NotContains,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Between,
    NotBetween,
}

/// How a filter compares the values of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueTest {
    Equal,
    NotEqual,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    Between,
    NotBetween,
}

file_words! {
    PivotDatePart {
        Year = "years",
        Quarter = "quarters",
        Month = "months",
        Day = "days",
        Hour = "hours",
        Minute = "minutes",
        Second = "seconds",
    }
    SortType {
        Manual = "manual",
        Ascending = "ascending",
        Descending = "descending",
    }
    ShownAsType {
        Normal = "normal",
        Difference = "difference",
        Percent = "percent",
        PercentDifference = "percentDiff",
        RunningTotal = "runTotal",
        PercentOfRow = "percentOfRow",
        PercentOfColumn = "percentOfCol",
        PercentOfTotal = "percentOfTotal",
        Index = "index",
        PercentOfParentRow = "percentOfParentRow",
        PercentOfParentColumn = "percentOfParentCol",
        PercentOfParent = "percentOfParent",
        PercentOfRunningTotal = "percentOfRunningTotal",
        RankAscending = "rankAscending",
        RankDescending = "rankDescending",
    }
    LabelTest {
        Equal = "captionEqual",
        NotEqual = "captionNotEqual",
        StartsWith = "captionBeginsWith",
        NotStartsWith = "captionNotBeginsWith",
        EndsWith = "captionEndsWith",
        NotEndsWith = "captionNotEndsWith",
        Contains = "captionContains",
        NotContains = "captionNotContains",
        Greater = "captionGreaterThan",
        GreaterOrEqual = "captionGreaterThanOrEqual",
        Less = "captionLessThan",
        LessOrEqual = "captionLessThanOrEqual",
        Between = "captionBetween",
        NotBetween = "captionNotBetween",
    }
    ValueTest {
        Equal = "valueEqual",
        NotEqual = "valueNotEqual",
        Greater = "valueGreaterThan",
        GreaterOrEqual = "valueGreaterThanOrEqual",
        Less = "valueLessThan",
        LessOrEqual = "valueLessThanOrEqual",
        Between = "valueBetween",
        NotBetween = "valueNotBetween",
    }
    PivotRankUnit {
        Item = "count",
        Percent = "percent",
        Sum = "sum",
    }
}

/// Throwaway: what this reader makes of each file, one line of JSON for each.
#[cfg(test)]
#[test]
fn zz_read_recorded_files() {
    use sheetwrite_document::{from_json, to_json, DefinedName, ObjectId, Table, Tab, Tabs};
    use std::fmt::Write as _;
    let quoted = |text: &str| to_json(&sheetwrite_document::CellText::new(text).unwrap());
    let mut out = String::new();
    for file in std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../recorded/files.txt")).unwrap().lines() {
        let read = std::panic::catch_unwind(|| {
            let mut one = String::new();
        let opened = crate::WorkbookReader::open(std::fs::File::open(format!("{}/../../recorded/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap(), &crate::Limits::default());
        let mut book = match opened {
            Ok(book) => book,
            Err(error) => { writeln!(one, "{{\"file\":{},\"error\":{}}}", quoted(file), quoted(&error.to_string())).unwrap(); return one; }
        };
        let sheet_names: Vec<String> = book.sheets().iter().map(|one| one.name.clone()).collect();
        let tabs = Tabs::of_file(sheet_names.iter().enumerate().map(|(at, name)| {
            from_json::<Tab>(&format!(r#"{{"sheetId":"s{at}","name":{},"visibility":"visible","kind":"worksheet"}}"#, quoted(name))).unwrap()
        }));
        let tables: Vec<Table> = book.tables().iter().map(|table| {
            let columns: Vec<_> = table.columns.iter().enumerate().map(|(at, column)| format!(r#"{{"id":"c{at}","name":{}}}"#, quoted(&column.name))).collect();
            from_json(&format!(r#"{{"id":{0},"name":{0},"area":{1},"columns":[{2}]}}"#, quoted(&table.name), to_json(&table.area), columns.join(","))).unwrap()
        }).collect();
        let names: Vec<DefinedName> = book.names().iter().filter(|name| name.sheet.is_none()).filter_map(|name| {
            let (sheet, area) = name.formula.rsplit_once('!')?;
            let sheet = sheet.trim_matches('\'').replace("''", "'");
            let at = sheet_names.iter().position(|one| *one == sheet)?;
            from_json(&format!(r#"{{"id":"n","name":{},"target":{{"cells":{{"sheetId":"s{at}","area":"{}"}}}}}}"#, quoted(&name.name), area.replace('$', ""))).ok()
        }).collect();
        let sources = PivotSources { tabs: &tabs, tables: &tables, names: &names };
        let mut pivots = Vec::new();
        for (at, name) in sheet_names.iter().enumerate() {
            let sheet_id = SheetId::new(&format!("s{at}")).unwrap();
            for pivot in book.pivots(at, &sheet_id, sources, || ObjectId::new("p").unwrap()).unwrap() {
                pivots.push(match pivot {
                    FilePivot::Read(read) => format!(r#"{{"sheet":{},"document":{}}}"#, quoted(name), to_json(&read.pivot)),
                    FilePivot::NotRead(unread) => format!(r#"{{"sheet":{},"name":{},"obstacle":"{:?}"}}"#, quoted(name), quoted(&unread.name), unread.obstacle),
                });
            }
        }
        writeln!(one, r#"{{"file":{},"pivots":[{}]}}"#, quoted(file), pivots.join(",")).unwrap();
            one
        });
        match read {
            Ok(line) => out.push_str(&line),
            Err(_) => writeln!(out, "{{\"file\":{},\"error\":\"panic\"}}", quoted(file)).unwrap(),
        }
    }
    std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../../recorded/rust.jsonl"), out).unwrap();
}
