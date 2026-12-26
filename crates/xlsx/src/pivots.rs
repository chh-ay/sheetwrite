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
