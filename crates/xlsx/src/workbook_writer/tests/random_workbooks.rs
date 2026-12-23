use std::io::Cursor;

use sheetwrite_base::{Area, Axis, CellError, CellPos, Col, Lines, Row};

use super::copies::read_sheets;
use super::{column, write};
use crate::{
    DefinedName, Limits, LinkedName, LinkedSheet, LinkedWorkbook, NewSheet, NewWorkbook, RowHeight,
    RowSettings, Table, Visibility, WorkbookReader, WrittenCell, WrittenFormula, WrittenValue,
};

const WORKBOOKS: u64 = 3_000;

/// Knuth's generator, so that a failure comes again with its seed.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        u32::try_from(self.0 >> 33).unwrap() % end
    }

    fn is_rare(&mut self) -> bool {
        self.below(40) == 0
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        let count = u32::try_from(choices.len()).unwrap();
        choices[usize::try_from(self.below(count)).unwrap()]
    }

    /// Mostly the place of a sheet that exists.
    fn sheet(&mut self, count: usize) -> usize {
        let end = u32::try_from(count).unwrap() + u32::from(self.is_rare());
        usize::try_from(self.below(end.max(1))).unwrap()
    }

    fn position(&mut self) -> CellPos {
        CellPos {
            row: Row::new(self.below(9)).unwrap(),
            col: Col::new(self.below(6)).unwrap(),
        }
    }

    fn text(&mut self) -> &'static str {
        self.pick(&[
            "a",
            "",
            " <b> ",
            "\n\t_x0041_",
            "\u{1}\u{1f600}",
            "=1",
            "Data",
            "data",
        ])
    }

    fn sheets(&mut self) -> Vec<NewSheet> {
        let names = ["Data", "A & B", "It's", "\u{e9}t\u{e9}", "data", "a/b"];
        let first = self.below(3);
        let count = 1 + self.below(3);
        (first..first + count)
            .map(|place| NewSheet {
                visibility: self.pick(&[
                    Visibility::Visible,
                    Visibility::Visible,
                    Visibility::Hidden,
                    Visibility::VeryHidden,
                ]),
                rows: self.rows(),
                ..NewSheet::new(names[usize::try_from(place).unwrap()])
            })
            .collect()
    }

    fn rows(&mut self) -> Vec<RowSettings> {
        (0..self.below(3))
            .map(|number| {
                let first = number * 5 + self.below(3);
                RowSettings {
                    rows: Lines::between(Axis::Row, first, first + self.below(3)).unwrap(),
                    height: (self.below(2) == 0).then(|| RowHeight {
                        points: f64::from(self.below(100)) / 4.0,
                        is_custom: self.below(2) == 0,
                    }),
                    style: (self.below(4) == 0).then(|| u32::from(self.is_rare())),
                    is_hidden: self.below(3) == 0,
                    outline_level: if self.is_rare() { 8 } else { 1 + self.below(7) },
                    is_collapsed: self.below(3) == 0,
                }
            })
            .collect()
    }

    fn names(&mut self, sheet_count: usize) -> Vec<DefinedName> {
        (0..self.below(4))
            .map(|number| DefinedName {
                name: format!("Name{}", if self.is_rare() { 0 } else { number }),
                sheet: (self.below(2) == 0).then(|| self.sheet(sheet_count)),
                formula: if self.is_rare() {
                    ""
                } else {
                    "Data!$A$1&\"<\""
                }
                .to_owned(),
                is_hidden: self.below(2) == 0,
                comment: (self.below(2) == 0).then(|| "a \"b\"".to_owned()),
            })
            .collect()
    }

    fn tables(&mut self, sheet_count: usize) -> Vec<Table> {
        (0..self.below(3))
            .map(|number| {
                let first = CellPos {
                    row: Row::new(number * 4).unwrap(),
                    col: Col::new(self.below(2)).unwrap(),
                };
                let last = CellPos {
                    row: Row::new(number * 4 + 1 + self.below(3)).unwrap(),
                    col: Col::new(2).unwrap(),
                };
                let column_count = 3 - first.col.index() + u32::from(self.is_rare());
                Table {
                    sheet: self.sheet(sheet_count),
                    name: format!("Table{}", if self.is_rare() { 0 } else { number }),
                    area: Area::new(first, last),
                    has_header_row: false,
                    has_totals_row: self.below(2) == 0,
                    is_filtered: false,
                    columns: (0..column_count)
                        .map(|place| column(&format!("Column {place}"), None))
                        .collect(),
                }
            })
            .collect()
    }

    fn links(&mut self) -> Vec<Option<LinkedWorkbook>> {
        (0..self.below(3))
            .map(|_| {
                let sheet = LinkedSheet {
                    name: "Plan".to_owned(),
                    cells: Vec::new(),
                    is_unread: self.is_rare(),
                };
                let name = LinkedName {
                    name: "Total".to_owned(),
                    sheet: (self.below(2) == 0).then(|| self.sheet(1)),
                    formula: "Plan!$A$1".to_owned(),
                };
                (!self.is_rare()).then(|| LinkedWorkbook {
                    address: "Budget%202024.xlsx".to_owned(),
                    sheets: vec![sheet],
                    names: vec![name],
                })
            })
            .collect()
    }

    fn cell(&mut self, at: CellPos) -> WrittenCell<'static> {
        let own_area = Area::new(at, at);
        let area = if self.is_rare() {
            Area::new(self.position(), self.position())
        } else {
            own_area
        };
        let index = self.below(2);
        let shared = if self.below(2) == 0 {
            WrittenFormula::SharedFirst {
                index,
                area,
                text: "A1+1",
            }
        } else {
            WrittenFormula::Normal("A1&\"<\"")
        };
        let formula = self.pick(&[
            None,
            None,
            Some(WrittenFormula::Normal("1+1")),
            Some(WrittenFormula::Array { area, text: "{1}" }),
            Some(WrittenFormula::Spilling {
                area,
                text: "_xlfn.SEQUENCE(1)",
            }),
            Some(shared),
        ]);
        let text = self.text();
        let value = self.pick(&[
            WrittenValue::Blank,
            WrittenValue::Number(f64::from(index) / 3.0),
            WrittenValue::Number(f64::INFINITY),
            WrittenValue::Bool(true),
            WrittenValue::Error(CellError::Spill),
            WrittenValue::ResultText(text),
            WrittenValue::TypedText(text),
            WrittenValue::TypedText("b"),
        ]);

        WrittenCell {
            style: u32::from(self.is_rare()),
            formula,
            ..WrittenCell::new(at, value)
        }
    }

    fn cells(&mut self) -> Vec<WrittenCell<'static>> {
        let mut places: Vec<_> = (0..self.below(12)).map(|_| self.position()).collect();
        if !self.is_rare() {
            places.sort_unstable();
            places.dedup();
        }

        places.into_iter().map(|at| self.cell(at)).collect()
    }
}

/// The settings of every single row, because the reader joins equal ones.
fn each_row(runs: &[RowSettings]) -> Vec<RowSettings> {
    let rows_of = |run: RowSettings| {
        (run.rows.first()..=run.rows.last()).map(move |row| RowSettings {
            rows: Lines::between(Axis::Row, row, row).unwrap(),
            ..run
        })
    };
    runs.iter().copied().flat_map(rows_of).collect()
}

fn filled_area(cell: &WrittenCell<'_>) -> Option<Area> {
    match cell.formula? {
        WrittenFormula::Array { area, .. } | WrittenFormula::Spilling { area, .. } => Some(area),
        WrittenFormula::Normal(_)
        | WrittenFormula::SharedFirst { .. }
        | WrittenFormula::SharedUse { .. }
        | WrittenFormula::Xml(_) => None,
    }
}

/// What the writer accepts, the reader opens and finds complete.
#[test]
fn every_accepted_workbook_opens_again() {
    let mut accepted_count = 0;
    let mut refused_count = 0;
    for seed in 0..WORKBOOKS {
        let mut random = Random(seed);
        let sheets = random.sheets();
        let names = random.names(sheets.len());
        let tables = random.tables(sheets.len());
        let links = random.links();
        let cells: Vec<_> = sheets.iter().map(|_| random.cells()).collect();
        let workbook = NewWorkbook {
            sheets: sheets.clone(),
            names: names.clone(),
            tables: tables.clone(),
            linked_workbooks: links.clone(),
            ..NewWorkbook::default()
        };

        let of_sheets: Vec<_> = cells.iter().map(Vec::as_slice).collect();
        let Ok(file) = write(workbook, &of_sheets) else {
            refused_count += 1;
            continue;
        };

        accepted_count += 1;
        let opened = WorkbookReader::open(Cursor::new(file.as_slice()), &Limits::default());
        let mut read = opened.unwrap_or_else(|error| panic!("seed {seed}: {error}"));
        assert_eq!(read.names(), names, "seed {seed}");
        assert_eq!(read.linked_workbooks(), links, "seed {seed}");
        assert_eq!(read.tables().len(), tables.len(), "seed {seed}");
        let read_sheets =
            read_sheets(&mut read).unwrap_or_else(|error| panic!("seed {seed}: {error}"));
        for ((of_sheet, written), sheet) in read_sheets.iter().zip(&cells).zip(&sheets) {
            assert_eq!(
                each_row(&of_sheet.rows),
                each_row(&sheet.rows),
                "seed {seed}"
            );
            let areas: Vec<_> = written.iter().filter_map(filled_area).collect();
            // A value in the area of a formula is part of its result.
            let is_something = |cell: &&WrittenCell<'_>| {
                let is_filled = areas.iter().any(|area| area.contains(cell.at));
                cell.formula.is_some() || (cell.value != WrittenValue::Blank && !is_filled)
            };
            let expected: Vec<_> = written
                .iter()
                .filter(is_something)
                .map(|cell| cell.at)
                .collect();
            let found: Vec<_> = of_sheet.cells.iter().map(|cell| cell.at).collect();
            assert_eq!(found, expected, "seed {seed}");
        }
    }

    assert!(
        accepted_count > 500 && refused_count > 500,
        "{accepted_count} and {refused_count}"
    );
}
