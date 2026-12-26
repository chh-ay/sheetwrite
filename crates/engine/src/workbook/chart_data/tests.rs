use sheetwrite_document::{
    from_json, to_json, Change, DocumentChanges, NumberFormat, ObjectId, SettingsChange, SheetArea,
    SheetId,
};

use super::plotted_chart;
use crate::store::CellStore;
use crate::workbook::{Answer, Label, NoChartData, PlottedChart, PlottedSeries, SourceProblem};

const ALL: usize = usize::MAX;

/// `Data` has months in A, numbers in B, and dates in C.
fn store() -> CellStore {
    let mut store = CellStore::new();
    let data = store.add_sheet(6, 12);
    store.set_sheet_name(data, "s1", "Data");
    for (row, (month, number)) in [("Jan", 1.5), ("Feb", 2.5), ("Mar", 4.0)]
        .iter()
        .enumerate()
    {
        store.set_string(data, row, 0, month, 0);
        store.set_number(data, row, 1, *number, 0);
    }
    store
}

fn cells(area: &str) -> String {
    format!(r#"{{"cells":{{"areas":[{{"sheetId":"s1","area":"{area}"}}]}}}}"#)
}

fn put_chart(store: &mut CellStore, chart_type: &str, data: &str) {
    let end = r#""xOffsetInEmu":0,"yOffsetInEmu":0"#;
    let chart = format!(
        r#"{{"id":"c1","anchor":{{"span":{{"from":{{"cell":"E1",{end}}},"to":{{"cell":"F9",{end}}}}}}},"layer":0,"chartType":"{chart_type}","data":{data}}}"#
    );
    let answer = store.change_objects(&format!(
        r#"[{{"type":"chart","sheetId":"s1","put":{chart}}}]"#
    ));
    assert!(!answer.contains("\"code\""), "{answer}");
}

fn put_series(store: &mut CellStore, chart_type: &str, series: &[String]) {
    let data = format!(r#"{{"series":[{}]}}"#, series.join(","));
    put_chart(store, chart_type, &data);
}

fn ask(store: &CellStore, most_points: usize) -> Result<Answer<PlottedChart>, NoChartData> {
    let (sheet, chart) = (SheetId::new("s1").unwrap(), ObjectId::new("c1").unwrap());
    plotted_chart(store, &sheet, &chart, most_points)
}

fn plotted(store: &CellStore, most_points: usize) -> PlottedChart {
    match ask(store, most_points) {
        Ok(Answer::Final(chart)) => chart,
        other => panic!("{other:?}"),
    }
}

fn name(series: &PlottedSeries) -> Vec<String> {
    let parts = series.name.as_ref().expect("the chart gives a name");
    parts.iter().map(shown).collect()
}

fn shown(label: &Label) -> String {
    to_json(&label.value)
}

/// The levels of the only categories, `-` where there is no label.
fn levels(chart: &PlottedChart) -> Vec<String> {
    let [categories] = &*chart.categories else {
        panic!("{:?}", chart.categories);
    };
    let show = |label: &Option<Label>| label.as_ref().map_or_else(|| "-".to_owned(), shown);
    let level = |level: &Vec<Option<Label>>| level.iter().map(show).collect::<Vec<_>>().join(" ");
    categories.levels.iter().map(level).collect()
}

/// The code of each value's format, `General` without one.
fn codes<'c>(chart: &'c PlottedChart, series: &PlottedSeries) -> Vec<&'c str> {
    let code = |format: &'c NumberFormat| format.shown_code().unwrap_or("General");
    let places = series.value_formats.iter();
    places.map(|place| code(&chart.formats[place.0])).collect()
}

#[test]
fn a_cell_without_a_number_is_a_gap_or_zero_as_in_excel() {
    let mut store = store();
    store.set_string(0, 3, 1, "n/a", 0);
    store.set_formula(0, 4, 1, "=1/0", 0);
    store.set_formula(0, 5, 1, "=B1*2", 0);
    store.set_formula(0, 7, 1, "=NA()", 0);
    store.set_formula(0, 8, 1, "=\"\"", 0);
    store.set_formula(0, 9, 1, "=1=1", 0);
    store.set_formula(0, 10, 1, "=1=2", 0);
    store.set_formula(0, 3, 0, "=NA()", 0);
    store.recompute(0);
    let series = format!(
        r#"{{"values":{},"categories":{}}}"#,
        cells("B1:B11"),
        cells("A1:A5")
    );
    put_series(&mut store, "column", &[series]);

    let chart = plotted(&store, ALL);
    let [series] = &*chart.series else {
        panic!("one series");
    };
    let formulas = [
        Some(0.0),
        Some(0.0),
        Some(3.0),
        None,
        None,
        Some(0.0),
        Some(1.0),
        Some(0.0),
    ];
    assert_eq!(series.values[..3], [Some(1.5), Some(2.5), Some(4.0)]);
    assert_eq!(series.values[3..], formulas);
    assert_eq!(series.name, None);
    assert_eq!(series.source_problem, None);
    assert_eq!(levels(&chart), [r##""Jan" "Feb" "Mar" "#N/A" -"##]);
}

#[test]
fn a_value_has_the_format_of_its_cell_or_else_of_its_column() {
    let mut store = store();
    let columns = r#"[
        {"firstIndex":0,"lastIndex":0,"settings":{"numberLocale":"it-IT"}},
        {"firstIndex":1,"lastIndex":1,"settings":{"numberLocale":"de-DE","format":{"numberFormat":{"code":"$0.00"}}}}
    ]"#;
    let changes = DocumentChanges {
        settings: vec![(
            SheetId::new("s1").unwrap(),
            SettingsChange::Columns(from_json(columns).unwrap()),
        )],
        ..DocumentChanges::default()
    };
    store.make_confirmed(&[Change::Document(changes)]).unwrap();
    let [percent, bold] = [
        r#"{"numberFormat":{"code":"0%"}}"#,
        r#"{"font":{"bold":true}}"#,
    ]
    .map(|format| store.style_number(format).unwrap());
    store.set_number(0, 1, 1, 2.5, percent);
    store.set_number(0, 2, 1, 4.0, bold);
    let series = format!(
        r#"{{"values":{},"categories":{}}}"#,
        cells("B1:B4"),
        cells("A1:A4")
    );
    put_series(&mut store, "line", &[series]);

    let chart = plotted(&store, ALL);
    let series = &chart.series[0];
    assert_eq!(codes(&chart, series), ["$0.00", "0%", "General", "$0.00"]);
    // Values and labels can come from columns with different languages.
    assert_eq!(series.number_locale.as_deref(), Some("de-DE"));
    assert_eq!(chart.categories[0].number_locale.as_deref(), Some("it-IT"));
}

#[test]
fn series_with_the_same_categories_share_them() {
    let mut store = store();
    let on = |categories: &str| {
        let values = cells("B1:B3");
        format!(
            r#"{{"values":{values},"categories":{}}}"#,
            cells(categories)
        )
    };
    let mut series = vec![on("A1:A3"); 20];
    series.push(on("A1:A2"));
    put_series(&mut store, "column", &series);

    let chart = plotted(&store, ALL);
    assert_eq!(chart.series_count, 21);
    assert_eq!(chart.categories.len(), 2);
    let places: Vec<_> = chart
        .series
        .iter()
        .map(|series| series.categories.unwrap().0)
        .collect();
    assert_eq!(places[..20], [0; 20]);
    assert_eq!(places[20], 1);
}

#[test]
fn a_reader_who_wants_fewer_points_learns_how_many_there_are() {
    let mut store = store();
    let of_cells = format!(
        r#"{{"values":{},"categories":{}}}"#,
        cells("B1:B3"),
        cells("A1:A4")
    );
    let typed = r#"{"values":{"values":[{"number":7},null,{"number":9}]},"categories":{"values":[{"text":"North"},{"number":3}]}}"#;
    put_series(&mut store, "column", &[of_cells, typed.to_owned()]);

    let chart = plotted(&store, 2);
    for (series, values) in chart
        .series
        .iter()
        .zip([[Some(1.5), Some(2.5)], [Some(7.0), None]])
    {
        assert_eq!(series.values, values);
        assert_eq!(series.value_formats.len(), 2);
        assert_eq!(series.point_count, 3);
    }
    let counts = chart.categories.iter().map(|labels| labels.label_count);
    assert_eq!(counts.collect::<Vec<_>>(), [4, 2]);
    assert!(chart.categories.iter().all(|own| own.levels[0].len() == 2));

    assert_eq!(
        plotted(&store, 3).series[1].values,
        [Some(7.0), None, Some(9.0)]
    );
}

#[test]
fn labels_in_several_lines_are_levels() {
    let mut store = store();
    // C has the year only where it begins.
    for (row, column, text) in [
        (0, 2, "2025"),
        (2, 2, "2026"),
        (0, 3, "a"),
        (1, 3, "b"),
        (2, 3, "a"),
    ] {
        store.set_string(0, row, column, text, 0);
    }
    let with = |values: &str| {
        let labels = cells("C1:D3");
        format!(r#"{{"values":{},"categories":{labels}}}"#, cells(values))
    };

    put_series(&mut store, "column", &[with("B1:B3")]);
    let down = plotted(&store, ALL);
    assert_eq!(levels(&down), [r#""2025" - "2026""#, r#""a" "b" "a""#]);
    assert_eq!(down.categories[0].label_count, 3);

    put_series(&mut store, "column", &[with("A1:B1")]);
    let along = plotted(&store, ALL);
    assert_eq!(
        levels(&along),
        [r#""2025" "a""#, r#"- "b""#, r#""2026" "a""#]
    );
    assert_eq!(along.categories[0].label_count, 2);

    // It reads numbers for its horizontal axis there.
    put_series(&mut store, "scatter", &[with("B1:B3")]);
    assert_eq!(
        levels(&plotted(&store, ALL)),
        [r#""2025" "a" - "b" "2026" "a""#]
    );
}

fn no_area(name: &str) -> Option<SourceProblem> {
    Some(SourceProblem::NoArea(name.to_owned()))
}

#[test]
fn a_name_stands_for_its_cells() {
    let mut store = store();
    let answer = store.set_names(&[crate::NameInput {
        name: "Sales",
        scope: -1,
        target: crate::NameTarget::Formula("=Data!$B$1:$B$3"),
    }]);
    assert!(answer.is_empty(), "{answer:?}");
    let named = |name: &str| {
        let values = format!(r#"{{"cells":{{"name":"{name}"}}}}"#);
        format!(r#"{{"values":{values},"name":{}}}"#, cells("A1:A2"))
    };
    put_series(
        &mut store,
        "column",
        &[named("Data!Sales"), named("sales"), named("Gone")],
    );

    let chart = plotted(&store, ALL);
    for series in &chart.series[..2] {
        assert_eq!(series.values, [Some(1.5), Some(2.5), Some(4.0)]);
        assert_eq!(name(series), [r#""Jan""#, r#""Feb""#]);
    }
    assert_eq!(chart.series[2].source_problem, no_area("Gone"));
    assert_eq!(chart.series[2].values, []);
}

#[test]
fn a_name_without_cells_is_named() {
    let mut store = store();
    let names = [("Sales", "=Data!$B$1:$B$3"), ("Five", "=5")];
    let answer = store.set_names(&names.map(|(name, formula)| crate::NameInput {
        name,
        scope: -1,
        target: crate::NameTarget::Formula(formula),
    }));
    assert!(answer.is_empty(), "{answer:?}");
    let named = |text: &str| {
        let cells = format!(r#"{{"cells":{{"name":"{text}"}}}}"#);
        format!(r#"{{"values":{cells},"name":{cells}}}"#)
    };
    put_series(&mut store, "column", &[named("Sales"), named("Five")]);
    assert_eq!(plotted(&store, ALL).series[0].source_problem, None);

    // The name stays, and its formula is `=#REF!` now.
    assert!(store.remove_rows(0, 0, 3).is_some());
    for (series, unusable) in plotted(&store, ALL).series.iter().zip(["Sales", "Five"]) {
        assert_eq!(series.source_problem, no_area(unusable));
        assert_eq!(name(series), [r##""#REF!""##]);
    }
}

#[test]
fn the_worst_problem_counts_and_the_values_come_first() {
    let named = |text: &str| format!(r#"{{"cells":{{"name":"{text}"}}}}"#);
    let gone = r#"{"cells":{"areas":[null]}}"#;
    let problem = |values: &str, categories: &str, name: &str| {
        let mut store = store();
        let series = format!(r#"{{"values":{values},"categories":{categories},"name":{name}}}"#);
        put_series(&mut store, "column", &[series]);
        plotted(&store, ALL).series[0].source_problem.clone()
    };
    // In the order of the alphabet, the name would come first or last.
    let [first, second, last] = ["A", "B", "Z"].map(named);

    assert_eq!(problem(&second, &last, &first), no_area("B"));
    assert_eq!(problem(&cells("B1:B2"), &second, &last), no_area("B"));
    assert_eq!(problem(&first, &second, gone), Some(SourceProblem::Gone));
}

#[test]
fn a_name_that_calculates_its_cells_is_not_gone() {
    let mut store = store();
    let answer = store.set_names(&[crate::NameInput {
        name: "Moving",
        scope: -1,
        target: crate::NameTarget::Formula("=OFFSET(Data!$B$1,0,0,COUNT(Data!$B:$B),1)"),
    }]);
    assert!(answer.is_empty(), "{answer:?}");
    let moving = r#"{"cells":{"name":"Moving"}}"#;
    let series = [
        format!(r#"{{"values":{moving},"name":{moving}}}"#),
        format!(r#"{{"values":{moving},"name":{{"cells":{{"areas":[null]}}}}}}"#),
    ];
    put_series(&mut store, "column", &series);

    let chart = plotted(&store, ALL);
    let [moving, without_name] = &*chart.series else {
        panic!("two series");
    };
    assert_eq!(moving.source_problem, Some(SourceProblem::NotCalculated));
    assert_eq!(moving.name, Some(Vec::new()));
    assert_eq!(moving.values, []);
    assert_eq!(without_name.source_problem, Some(SourceProblem::Gone));
}

#[test]
fn an_empty_cell_gives_an_empty_name() {
    let mut store = store();
    let named = format!(r#"{{"values":{},"name":{}}}"#, cells("B1:B2"), cells("F1"));
    put_series(&mut store, "column", &[named]);

    // Without any name, Excel shows "Series1".
    assert_eq!(plotted(&store, ALL).series[0].name, Some(Vec::new()));
}

#[test]
fn a_series_stays_without_its_cells() {
    let mut store = store();
    let gone = r#"{"cells":{"areas":[null]}}"#;
    let series = [
        format!(r#"{{"values":{gone}}}"#),
        format!(r#"{{"values":{},"name":{gone}}}"#, cells("B1:B2")),
        format!(r#"{{"values":{},"categories":{gone}}}"#, cells("B1:B2")),
        // A chart can read whole columns, but this sheet has 12 rows.
        format!(r#"{{"values":{},"name":{{"text":"All"}}}}"#, cells("B:B")),
    ];
    put_series(&mut store, "column", &series);

    let chart = plotted(&store, ALL);
    let problems = chart.series.iter().map(|own| own.source_problem.clone());
    let gone = || Some(SourceProblem::Gone);
    assert_eq!(problems.collect::<Vec<_>>(), [gone(), gone(), gone(), None]);
    assert_eq!(name(&chart.series[1]), [r##""#REF!""##]);
    assert_eq!(name(&chart.series[3]), [r#""All""#]);
    assert_eq!(chart.series[3].point_count, 12);
}

#[test]
fn an_answer_without_all_rows_says_so() {
    let mut store = store();
    let paged = store.new_paged_sheet(2, 1_000, 0, 1 << 20, 0).unwrap();
    store.set_sheet_name(paged, "s2", "Orders");
    store.set_formula(0, 3, 1, "=SUM(Orders!A1:A9)", 0);
    store.recompute(0);
    let orders = r#"{"cells":{"areas":[{"sheetId":"s2","area":"A1:A9"}]}}"#;
    let series = [
        format!(r#"{{"values":{orders},"categories":{orders}}}"#),
        format!(r#"{{"values":{}}}"#, cells("B1:B4")),
        format!(r#"{{"values":{}}}"#, cells("B1:B3")),
    ];
    put_series(&mut store, "column", &series);

    let Ok(Answer::Unfinished { so_far, missing }) = ask(&store, ALL) else {
        panic!("rows are missing");
    };
    let waiting = |sheet: &str, area: &str| {
        from_json::<SheetArea>(&format!(r#"{{"sheetId":"{sheet}","area":"{area}"}}"#)).unwrap()
    };
    assert_eq!(
        missing.waiting(),
        [waiting("s2", "A1:A9"), waiting("s1", "B1:B4")]
    );
    assert_eq!(so_far.series[0].values, [None; 9]);
    assert_eq!(so_far.series[2].values, [Some(1.5), Some(2.5), Some(4.0)]);
}

#[test]
fn a_chart_over_a_pivot_has_no_cells_to_read() {
    let mut store = store();
    assert_eq!(ask(&store, ALL), Err(NoChartData::NoSuchChart));

    put_chart(&mut store, "column", r#"{"pivot":{"pivotId":"p1"}}"#);
    assert_eq!(ask(&store, ALL), Err(NoChartData::OverPivot));
}
