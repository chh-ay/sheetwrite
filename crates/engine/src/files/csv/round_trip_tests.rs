use sheetwrite_delimited::{
    ByteOrderMark, Encoding, Limit, Limits, LineEnd, ProblemKind, QuotedBreak, ReadError,
    ReadOptions, SeparatorLine, WriteOptions,
};

use super::column::{ColumnRequest, ColumnSummary};
use super::export::{used_size, Content, Export, ExportOptions};
use super::field::{ColumnType, Convert};
use super::import::{Import, ImportOptions, LoadedFile, QuotedFields};
use super::number_text::push_number;
use crate::calculate::text_entry::Conventions;
use crate::calculate::text_entry::EntryFormat;
use crate::convert::u32_from_usize;
use crate::find_and_sort::find::formats::FormatTable;
use crate::number_text::number_locale::NumberLocale;
use crate::sheet::cells::payload_num;
use crate::sheet::cells::payload_str_id;
use crate::sheet::cells::MAX_DENSE_CELLS;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::bulk_load::LoadRefusal;
use crate::store::CellStore;
use crate::tests::support::test_clock;
use crate::value::types::FormulaError;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_EMPTY;
use crate::value::types::KIND_ERROR;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;
use sheetwrite_base::format_code::NumberForm;

#[derive(Clone, Debug, PartialEq)]
enum Cell {
    Blank,
    Number(f64),
    Text(String),
    Boolean(bool),
    Error(FormulaError),
}

fn text(value: &str) -> Cell {
    Cell::Text(value.to_owned())
}

fn options() -> ImportOptions {
    ImportOptions {
        read: ReadOptions {
            encoding: None,
            delimiter: None,
            separator_line: SeparatorLine::Instruction,
            quoted_break: QuotedBreak::Text,
            limits: Limits {
                rows_max: 1_048_576,
                columns_max: 16_384,
                field_bytes_max: 1 << 20,
            },
        },
        convert: Convert::KeepIdentifiers,
        conventions: Conventions::us(),
        columns: Vec::new(),
        quoted_fields: QuotedFields::KeepTextWhereNeedless,
        first_rows_max: 0,
        cells_max: 20_000_000,
        leaves_out_rows: false,
    }
}

fn read(bytes: &[u8], options: ImportOptions) -> LoadedFile {
    let mut import = Import::new(options, test_clock());
    import.push(bytes).expect("the file is within the limits");
    import.finish().expect("the file is within the limits")
}

/// Attaches `import` to a new sheet of `store`, each format as its own style.
fn attach(store: &mut CellStore, file: LoadedFile) -> SheetHandle {
    let (rows, columns) = file.size();
    let sheet = store.try_add_sheet(columns, rows).expect("the cells fit");
    let styles: Vec<u32> = (0..u32_from_usize(EntryFormat::ALL.len())).collect();
    file.attach(store, sheet, &styles).expect("no cell is lost");
    store.commit_sources();
    sheet
}

fn cells(store: &CellStore, sheet: SheetHandle) -> Vec<Vec<Cell>> {
    let data = &store.sheets[sheet];
    let cell = |row, column| {
        let (kind, payload) = data.resolved_cell(row, column, &store.formula_slots);
        match kind {
            KIND_EMPTY => Cell::Blank,
            KIND_NUMBER => Cell::Number(payload_num(payload)),
            KIND_STRING => text(store.strings.get(payload_str_id(payload)).expect("a text")),
            KIND_BOOL => Cell::Boolean(payload_num(payload) != 0.0),
            KIND_ERROR => Cell::Error(FormulaError::from_calculated_or_value_error(payload)),
            other => panic!("unexpected kind {other}"),
        }
    };

    let columns = data.cells.n_cols();
    (0..data.cells.row_count())
        .map(|row| (0..columns).map(|column| cell(row, column)).collect())
        .collect()
}

fn read_cells(bytes: &[u8], options: ImportOptions) -> Vec<Vec<Cell>> {
    let mut store = CellStore::new();
    let sheet = attach(&mut store, read(bytes, options));
    cells(&store, sheet)
}

fn write(store: &CellStore, sheet: SheetHandle, encoding: Encoding) -> Vec<u8> {
    let formats = EntryFormat::ALL.map(|format| format.code(&Conventions::us()).into_owned());
    let table = FormatTable {
        locales: Vec::new(),
        tags: Vec::new(),
        codes: formats.to_vec(),
        style_codes: (1..=u32_from_usize(EntryFormat::ALL.len())).collect(),
        column_codes: Vec::new(),
        column_tags: Vec::new(),
        formulas: false,
    };

    let shape = &store.sheets[sheet].cells;
    let mut export = Export::new(
        sheet,
        ExportOptions {
            write: WriteOptions {
                delimiter: b',',
                line_end: LineEnd::CarriageReturnLineFeed,
                encoding,
                mark: ByteOrderMark::Written,
            },
            content: Content::Values,
            prefix_formula_like_text: false,
            columns: (0..u32_from_usize(shape.n_cols())).collect(),
        },
        table,
    )
    .expect("a whole table");
    let rows: Vec<u32> = (0..u32_from_usize(shape.row_count())).collect();
    export.rows(store, sheet, &rows);
    export.take()
}

#[test]
fn rows_past_the_limit_are_left_out_on_request() {
    let at_most = |rows_max| {
        let mut options = options();
        options.read.limits.rows_max = rows_max;
        options.leaves_out_rows = true;
        options
    };

    // The second row is uneven, which must still be reported.
    let file = b"a,=1+1\n\"b\nb\"\n\nd,4\n";
    for split in 0..=file.len() {
        for rows_max in 1..=5 {
            let mut import = Import::new(at_most(rows_max), test_clock());
            let (start, end) = file.split_at(split);
            import.push(start).expect("a limit on rows ends the read");
            import.push(end).expect("a limit on rows ends the read");
            let read = import.finish().expect("a limit on rows ends the read");

            assert_eq!(read.has_left_out_rows(), rows_max < 4, "{split} {rows_max}");
            assert_eq!(read.size().0, rows_max.min(4), "{split} {rows_max}");
            let uneven = read
                .problems()
                .map(|problems| problems.of(ProblemKind::UnevenRow).count);
            assert_eq!(
                uneven,
                Some(usize::from(rows_max > 1)),
                "{split} {rows_max}"
            );

            let mut store = CellStore::new();
            let sheet = attach(&mut store, read);
            assert_eq!(cells(&store, sheet)[0][0], text("a"), "{split} {rows_max}");
        }
    }
}

#[test]
fn the_used_size_ends_at_the_last_value() {
    // A small sheet is one block of cells, a large one has pages.
    for row_count in [100, MAX_DENSE_CELLS.div_ceil(5) + 1] {
        let mut store = CellStore::new();
        let sheet = SheetHandle::from_raw(store.add_sheet(5, row_count));
        assert_eq!(used_size(&store, sheet, &[0, 1, 2, 3, 4], None), (0, 0));

        let last = row_count - 1;
        store.set_number(sheet.raw(), 60, 1, 1.0, 0);
        store.set_formula(sheet.raw(), last, 2, "1+1", 0);
        assert_eq!(store.sheets[sheet].cells.is_paged(), row_count > 100);
        assert_eq!(
            used_size(&store, sheet, &[0, 1, 2, 3, 4], None),
            (row_count, 3)
        );
        assert_eq!(used_size(&store, sheet, &[3, 1], None), (61, 2));

        // The view turns the rows around, or leaves the last one out.
        let mut order: Vec<u32> = (0..u32_from_usize(row_count)).rev().collect();
        let turned = (row_count - 60, 3);
        assert_eq!(used_size(&store, sheet, &[0, 1, 2], Some(&order)), turned);
        order.remove(0);
        let shown = (row_count - 61, 2);
        assert_eq!(used_size(&store, sheet, &[0, 1, 2], Some(&order)), shown);
    }
}

/// Reads `file`, writes the sheet and reads that again.
fn assert_round_trip(file: &str) {
    let mut store = CellStore::new();
    let sheet = attach(&mut store, read(file.as_bytes(), options()));
    let first = cells(&store, sheet);
    for encoding in [Encoding::Utf8, Encoding::Utf16LittleEndian] {
        let written = write(&store, sheet, encoding);
        assert_eq!(read_cells(&written, options()), first, "{encoding:?}");
    }
}

#[test]
fn a_file_becomes_typed_cells() {
    let file =
        "id,amount,when,ok\r\n00123,1.50,2024-01-02,TRUE\r\n10124,,2024-01-03 12:00,FALSE\r\n";
    let import = read(file.as_bytes(), options());
    let types: Vec<ColumnSummary> = import.columns().iter().map(|one| one.summary()).collect();
    let found: Vec<_> = types
        .iter()
        .map(|one| (one.column_type, one.others.count))
        .collect();
    assert_eq!(
        found,
        [
            (Some(ColumnType::Text), 0),
            (Some(ColumnType::Number), 0),
            (Some(ColumnType::Date), 0),
            (Some(ColumnType::Boolean), 0),
        ]
    );

    let mut store = CellStore::new();
    let sheet = attach(&mut store, import);
    assert_eq!(
        cells(&store, sheet),
        [
            vec![text("id"), text("amount"), text("when"), text("ok")],
            vec![
                text("00123"),
                Cell::Number(1.5),
                Cell::Number(45_293.0),
                Cell::Boolean(true)
            ],
            vec![
                text("10124"),
                Cell::Blank,
                Cell::Number(45_294.5),
                Cell::Boolean(false)
            ],
        ],
        "an identifier keeps its whole column text"
    );
    let styles = &store.sheets[sheet].cells;
    assert_eq!(
        styles.style_at(styles.index(1, 2)),
        EntryFormat::ShortDate.index()
    );
}

#[test]
fn values_and_types_survive_a_round_trip() {
    assert_round_trip(concat!(
        "name,\"\",\"00123\",\"TRUE\",\"#N/A\",\"1/2/2024\",\"5%\"\r\n",
        "0.1,1.7976931348623157E+308,4.9E-324,-1.5E-7,123456789012345,1E+15,0.30000000000000004\n",
        "7%,12.345678901234567%,0.07%,-2.5%,1000%,0%,14.000000000000002%\n",
        "2024-02-29,1900-01-01,9999-12-31,2024-01-02 23:59:59.999,03:04:05.678,27:00:00,0:00\n",
        "\"a\r\nb\",\"say \"\"hi\"\"\",\"x,y\",😀,\" lead\",=1+1,'q\n",
        "\n",
        "#DIV/0!,#n/a,true,FALSE,#SPILL!,,\"\"\n",
    ));
}

#[test]
fn a_file_that_quotes_every_field_still_converts() {
    let rows = read_cells(b"\"1\",\"\",\"x\"\n\"2\",\"3\",\"4\"\n", options());
    assert_eq!(
        rows,
        [
            vec![Cell::Number(1.0), Cell::Blank, text("x")],
            vec![Cell::Number(2.0), Cell::Number(3.0), Cell::Number(4.0)],
        ]
    );
}

/// As `COPY … (FORMAT csv, HEADER, FORCE_QUOTE *)` of PostgreSQL writes it.
#[test]
fn names_without_quotes_do_not_make_quoted_values_text() {
    let rows = read_cells(b"n,note\n\"1\",\"plain\"\n\"2\",\n", options());
    assert_eq!(
        rows,
        [
            vec![text("n"), text("note")],
            vec![Cell::Number(1.0), text("plain")],
            vec![Cell::Number(2.0), Cell::Blank],
        ]
    );
}

#[test]
fn what_quotes_mean_does_not_change_within_a_file() {
    let quoted = "\"1\",\"x\"\n".repeat(40_000);
    let rows = read_cells(format!("{quoted}2,y\n\"3\",\"z\"\n").as_bytes(), options());
    assert_eq!(rows.first(), Some(&vec![Cell::Number(1.0), text("x")]));
    assert_eq!(rows.last(), Some(&vec![Cell::Number(3.0), text("z")]));
}

#[test]
fn a_sheet_of_texts_that_look_like_numbers_survives_a_round_trip() {
    assert_round_trip("code\n\"1\"\n\"1/2/2024\"\n\"TRUE\"\n");
}

#[test]
fn quotes_that_a_comma_needs_do_not_make_text() {
    let rows = read_cells(b"total,\"1,234.50\",\"5\"\n", options());
    assert_eq!(rows, [vec![text("total"), Cell::Number(1234.5), text("5")]]);
}

#[test]
fn columns_take_the_types_the_caller_gives() {
    let import = read(
        b"zip,skip,count\n01234,a,5\n99999,b,many\n",
        ImportOptions {
            columns: vec![
                ColumnRequest::Typed(ColumnType::Number),
                ColumnRequest::Skip,
                ColumnRequest::Typed(ColumnType::Number),
            ],
            ..options()
        },
    );
    let others = import.columns()[2].summary().others;
    assert_eq!((others.count, others.places[0].row), (1, 2));

    let mut store = CellStore::new();
    let sheet = attach(&mut store, import);
    assert_eq!(
        cells(&store, sheet),
        [
            vec![text("zip"), text("count")],
            vec![Cell::Number(1234.0), Cell::Number(5.0)],
            vec![Cell::Number(99_999.0), text("many")],
        ]
    );
}

#[test]
fn excels_rule_enters_formulas_that_parse() {
    let excel = ImportOptions {
        convert: Convert::LikeExcel,
        ..options()
    };

    let rows = read_cells(b"2,=A1*3,+1+1,@SUM(1),=foo(,-,00123\n", excel);
    assert_eq!(
        rows,
        [vec![
            Cell::Number(2.0),
            Cell::Number(6.0),
            Cell::Number(2.0),
            Cell::Number(1.0),
            text("=foo("),
            text("-"),
            Cell::Number(123.0),
        ]]
    );
}

#[test]
fn any_split_of_the_bytes_reads_the_same() {
    let file = "é,\"x\r\ny\"\r\n1.5,\"a\"\"b\"\n00123,7%\n";
    let whole = read_cells(file.as_bytes(), options());
    for at in 0..=file.len() {
        let mut import = Import::new(options(), test_clock());
        for part in <[&[u8]; 2]>::from(file.as_bytes().split_at(at)) {
            import.push(part).expect("the file is within the limits");
        }

        let file = import.finish().expect("the file is within the limits");
        let mut store = CellStore::new();
        let sheet = attach(&mut store, file);
        assert_eq!(cells(&store, sheet), whole, "cut at {at}");
    }
}

#[test]
fn a_sheet_that_holds_too_much_is_refused_and_leaves_the_store_as_it_was() {
    let few_cells = ImportOptions {
        cells_max: 5,
        ..options()
    };
    let mut import = Import::new(few_cells, test_clock());

    import
        .push(b"1\n2\n3,4,5\n6\n")
        .expect("a sample is only kept");
    let refused = import.finish().err();
    let two_fit = LoadRefusal::TooManyCells { rows_that_fit: 2 };
    assert_eq!(refused, Some(ReadError::Refused(two_fit)));

    let mut rows = options();
    rows.read.limits.rows_max = 1;
    let mut import = Import::new(rows, test_clock());
    import.push(b"1\n2\n").expect("a sample is only kept");
    let Err(ReadError::TooLarge { limit, place }) = import.finish() else {
        panic!("the second row is one too many");
    };

    assert_eq!((limit, place.row), (Limit::Rows, 1));
}

#[test]
fn a_cell_the_formula_bar_and_a_file_agree_on_what_is_a_date() {
    const NUMBER: f64 = 45_000.6;
    let locale = NumberLocale::us();

    for (code, in_cell, in_bar, in_file) in [
        (
            "aaa",
            "Wed",
            Some("3/15/2023  2:24:00 PM"),
            "2023-03-15 14:24:00",
        ),
        (
            "mmmm",
            "March",
            Some("3/15/2023  2:24:00 PM"),
            "2023-03-15 14:24:00",
        ),
        (
            "e",
            "2023",
            Some("3/15/2023  2:24:00 PM"),
            "2023-03-15 14:24:00",
        ),
        ("AM/PM", "PM", None, "45000.6"),
        ("@_d", "45000.6", None, "45000.6"),
    ] {
        let mut text = String::new();
        push_number(&mut text, NUMBER, NumberForm::of_code(code));
        assert_eq!(locale.cell_text(NUMBER, code), in_cell, "{code}");
        assert_eq!(
            locale.formula_bar_text(NUMBER, code).as_deref(),
            in_bar,
            "{code}"
        );
        assert_eq!(text, in_file, "{code}");
    }
}
