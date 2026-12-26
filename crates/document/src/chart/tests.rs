use sheetwrite_base::place::Axis;
use sheetwrite_base::place::Lines;
use sheetwrite_base::shift::LineShift;
use sheetwrite_base::shift::Shift;

use super::{Chart, PivotChartData};
use crate::document::ids::ObjectScope;
use crate::document::ids::SheetId;
use crate::document::Document;
use crate::edit::moved_cells::AfterMove;
use crate::edit::moved_cells::FollowsCells;
use crate::edit::moved_cells::MovedCells;
use crate::edit::moved_cells::WithoutMissingSheets;
use crate::record::{from_json, to_json, RecordError};

/// On rows 5 to 14 of `charts`; it reads rows 2 to 5 of `data`.
const CHART: &str = concat!(
    r#"{"id":"c1","anchor":{"span":{"#,
    r#""from":{"cell":"E5","xOffsetInEmu":0,"yOffsetInEmu":0},"#,
    r#""to":{"cell":"I15","xOffsetInEmu":0,"yOffsetInEmu":0}}},"#,
    r#""layer":2,"chartType":"column","data":{"series":[{"#,
    r#""name":{"cells":{"areas":[{"sheetId":"data","area":"B1"}]}},"#,
    r#""values":{"cells":{"areas":[{"sheetId":"data","area":"B2:B5"}]}},"#,
    r#""categories":{"values":[{"text":"North"},null,{"number":3}]}}]}}"#
);

fn remove_rows(sheet: &str, first: u32, last: u32) -> String {
    let chart: Chart = from_json(CHART).unwrap();
    let edited = SheetId::new(sheet).unwrap();
    let removed = LineShift::Remove(Lines::between(Axis::Row, first - 1, last - 1).unwrap());
    let moved = MovedCells::on_sheet(&edited, Shift::Lines(removed));
    let scope = ObjectScope::Sheet(SheetId::new("charts").unwrap());

    match chart.after_move(&scope, &moved) {
        AfterMove::Same => String::from("same"),
        AfterMove::Changed { on_own_sheet, .. } => {
            on_own_sheet.map_or_else(|| String::from("gone"), |after| to_json(&after))
        }
        AfterMove::Refused(refusal) => format!("{refusal:?}"),
    }
}

#[test]
fn is_written_as_it_was_read() {
    let chart: Chart = from_json(CHART).unwrap();

    assert_eq!(to_json(&chart), CHART);
}

#[test]
fn place_and_sources_follow_their_own_sheet() {
    // Values: rows 2 to 5 without row 3. The name stays.
    let shorter = CHART.replace("B2:B5", "B2:B4");
    assert_eq!(remove_rows("data", 3, 3), shorter);

    let without_name = CHART.replacen(r#"{"sheetId":"data","area":"B1"}"#, "null", 1);
    let after = remove_rows("data", 1, 1);
    assert!(
        after.contains(r#""name":{"cells":{"areas":[null]}}"#),
        "{after}"
    );
    assert_eq!(
        after.matches("null").count(),
        without_name.matches("null").count()
    );

    let higher = CHART.replace("E5", "E3").replace("I15", "I13");
    assert_eq!(remove_rows("charts", 1, 2), higher);
    assert_eq!(remove_rows("charts", 5, 14), "gone");
    assert_eq!(remove_rows("other", 1, 20), "same");
}

#[test]
fn a_chart_stays_without_the_sheet_it_reads() {
    let chart: Chart = from_json(CHART).unwrap();
    let left_with = |sheets: &[&str]| {
        let document = Document::with_sheets(sheets);
        chart.without_missing_sheets(document.tabs())
    };

    assert_eq!(left_with(&["charts", "data"]), WithoutMissingSheets::Same);

    let WithoutMissingSheets::Changed(left) = left_with(&["charts"]) else {
        panic!("it still reads the missing sheet");
    };
    let gone = CHART
        .replace(r#"{"sheetId":"data","area":"B1"}"#, "null")
        .replace(r#"{"sheetId":"data","area":"B2:B5"}"#, "null");
    assert_eq!(to_json(&left), gone);
}

#[test]
fn a_chart_on_a_pivot_has_no_series() {
    let start = CHART.split(r#""data":"#).next().unwrap();
    let with_data = |data: &str| from_json::<Chart>(&format!(r#"{start}"data":{data}}}"#));
    let pivot = r#"{"pivot":{"pivotId":"p1","valueFields":[1,0]}}"#;

    assert!(with_data(pivot).is_ok());

    for wrong in [
        "{}",
        r#"{"pivot":{"pivotId":"p1","valueFields":[1,1]}}"#,
        r#"{"pivot":{"pivotId":"p1","valueFields":[255]}}"#,
        r#"{"series":[],"pivot":{"pivotId":"p1"}}"#,
    ] {
        assert!(with_data(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_pivot_series_has_one_format() {
    let read = |series: &str| {
        let data = format!(r#"{{"pivotId":"p1","series":[{series}]}}"#);
        from_json::<PivotChartData>(&data).map(|read| assert_eq!(to_json(&read), data))
    };
    let north = r#"{"items":["North",null],"valueField":0,"format":{"smooth":true}}"#;
    let without_items = r#"{"valueField":0}"#;

    // An empty text isn't an empty cell, and case counts.
    for other in [
        r#"{"items":["North",""],"valueField":0}"#,
        r#"{"items":["north",null],"valueField":0}"#,
        r#"{"items":["North",null],"valueField":1}"#,
        r#"{"items":["North"],"valueField":0}"#,
        without_items,
    ] {
        assert_eq!(read(&format!("{north},{other}")), Ok(()), "{other}");
    }

    let repeated = Err(RecordError::InvalidField(String::from("series")));
    let empty_items = r#"{"items":[],"valueField":0}"#;
    assert_eq!(read(&format!("{north},{north}")), repeated);
    assert_eq!(read(&format!("{without_items},{empty_items}")), repeated);

    // One item for each column field, of which a pivot has at most 256.
    let with_items = |count: usize| {
        let items = vec!["1"; count].join(",");
        read(&format!(r#"{{"items":[{items}],"valueField":0}}"#))
    };
    assert_eq!(with_items(256), Ok(()));
    assert!(with_items(257).is_err());
}

#[test]
fn names_the_setting_that_is_out_of_range() {
    let with = |setting: &str| {
        let text = CHART.replacen('{', &format!("{{{setting},"), 1);
        from_json::<Chart>(&text).err()
    };
    let invalid = |path: &str| Some(RecordError::InvalidField(path.to_owned()));

    for setting in [
        r#""gapWidthPercent":500"#,
        r#""overlapPercent":-100"#,
        r#""axes":{"vertical":{"bounds":{"minimum":-1.5,"maximum":2},"majorUnit":0.5}}"#,
        r#""chartArea":{"fill":{"none":true},"line":{"widthInPoints":0.75}}"#,
        r#""dataLabels":{}"#,
    ] {
        assert_eq!(with(setting), None, "{setting}");
    }

    assert_eq!(with(r#""gapWidthPercent":501"#), invalid("gapWidthPercent"));
    assert_eq!(with(r#""holeSizePercent":0"#), invalid("holeSizePercent"));
    assert_eq!(
        with(r#""axes":{"vertical":{"bounds":{"minimum":2,"maximum":2}}}"#),
        invalid("axes.vertical.bounds")
    );
    assert_eq!(
        with(r#""axes":{"vertical":{"majorUnit":0}}"#),
        invalid("axes.vertical.majorUnit")
    );
    assert_eq!(
        with(r#""legend":{"deletedEntries":[2,1]}"#),
        invalid("legend.deletedEntries")
    );
}
