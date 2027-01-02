use sheetwrite_document::{from_json, to_json, Color, ProblemCode, ProblemSeverity};

use super::*;

/// Red, no color, and a format that is no single color.
fn colors() -> [Option<FilterColor>; 3] {
    let red: Color = from_json(r##""#ff0000""##).unwrap();
    let of = |color| Some(FilterColor { color });
    [of(Some(red)), of(None), None]
}

fn filtered(columns: &str) -> (FileFilter, Vec<ProblemCode>) {
    let written = format!("<autoFilter>{columns}</autoFilter>");
    let mut xml = XmlReader::new(written.as_bytes(), "table1.xml");
    xml.next_token().unwrap();

    let mut problems = FileProblems::default();
    let filter = read_filter(&mut xml, &colors(), &mut problems).unwrap();
    let codes = problems.as_slice().iter().map(|problem| problem.code);
    (filter, codes.collect())
}

#[test]
fn reads_every_kind_of_condition() {
    for (written, condition) in [
        (
            r#"<filters blank="1"><filter val="a_x000a_b"/><filter val="7.50"/></filters>"#,
            r#"{"values":{"texts":["a\nb","7.50"],"includesBlanks":true,"periods":[]}}"#,
        ),
        // Parts below the one that counts say nothing.
        (
            r#"<filters><dateGroupItem year="2024" month="2" day="1" dateTimeGrouping="month"/></filters>"#,
            r#"{"values":{"texts":[],"periods":[{"year":2024,"month":2}]}}"#,
        ),
        (
            r#"<customFilters><customFilter val="a*"/></customFilters>"#,
            r#"{"compare":{"first":{"operator":"equal","operand":{"text":"a*"}}}}"#,
        ),
        (
            r#"<customFilters><customFilter operator="notEqual" val=" "/></customFilters>"#,
            r#"{"compare":{"first":{"operator":"notEqual","operand":{"text":""}}}}"#,
        ),
        (
            r#"<customFilters and="1"><customFilter operator="greaterThan" val="2"/><customFilter operator="lessThanOrEqual" val="5.5"/></customFilters>"#,
            r#"{"compare":{"first":{"operator":"greater","operand":{"number":2}},"second":{"join":"and","comparison":{"operator":"lessOrEqual","operand":{"number":5.5}}}}}"#,
        ),
        (
            r#"<top10 val="10" filterVal="3"/>"#,
            r#"{"top":{"count":10}}"#,
        ),
        (
            r#"<top10 top="0" percent="1" val="25"/>"#,
            r#"{"top":{"count":25,"countsPercent":true,"takesLowest":true}}"#,
        ),
        (
            r#"<dynamicFilter type="M2" val="1" maxVal="2"/>"#,
            r#"{"dynamic":"M2"}"#,
        ),
        (
            r#"<colorFilter dxfId="0"/>"#,
            r##"{"fillColor":{"color":"#ff0000"}}"##,
        ),
        (
            r#"<colorFilter dxfId="0" cellColor="0"/>"#,
            r##"{"fontColor":{"color":"#ff0000"}}"##,
        ),
        (r#"<colorFilter dxfId="1"/>"#, r#"{"fillColor":{}}"#),
    ] {
        let (filter, problems) = filtered(&format!(
            r#"<filterColumn colId="3">{written}</filterColumn>"#
        ));

        let [column] = filter.columns.as_slice() else {
            panic!("{written}: {} columns", filter.columns.len());
        };
        assert_eq!(
            column.condition.as_ref().map(to_json).as_deref(),
            Some(condition),
            "{written}"
        );
        assert_eq!((column.place, column.hides_button), (3, false), "{written}");
        assert_eq!(problems, [], "{written}");
    }
}

#[test]
fn a_column_with_only_a_hidden_button_has_no_condition() {
    for attribute in [r#"hiddenButton="1""#, r#"showButton="0""#] {
        let (filter, problems) = filtered(&format!(r#"<filterColumn colId="1" {attribute}/>"#));

        assert!(filter.columns[0].hides_button && filter.columns[0].condition.is_none());
        assert_eq!(filter.condition_count, 0, "{attribute}");
        assert_eq!(problems, [], "{attribute}");
    }
}

/// Half a condition would hide other rows than the file does.
#[test]
fn a_condition_that_cannot_be_read_whole_is_left_out_and_reported() {
    for written in [
        r#"<iconFilter iconSet="3Arrows" iconId="1"/>"#,
        r#"<dynamicFilter type="null"/>"#,
        r#"<top10 val="0"/>"#,
        r#"<colorFilter dxfId="2"/>"#,
        r#"<colorFilter dxfId="9"/>"#,
        r#"<customFilters><customFilter operator="like" val="1"/></customFilters>"#,
        "<customFilters/>",
        r#"<extLst><ext uri="{1AD28BCE-077C-4C59-8B6E-1921CE8616D4}"/></extLst>"#,
        r#"<filters><filter val="1"/><dateGroupItem year="2024" dateTimeGrouping="day"/></filters>"#,
    ] {
        let next = r#"<filterColumn colId="2" hiddenButton="1"/>"#;
        let (filter, problems) = filtered(&format!(
            r#"<filterColumn colId="0">{written}</filterColumn>{next}"#
        ));

        let places: Vec<_> = filter.columns.iter().map(|column| column.place).collect();
        assert_eq!(places, [2], "{written}");
        assert_eq!(filter.condition_count, 1, "it hides rows: {written}");
        assert_eq!(problems, [ProblemCode::ContentNotRead], "{written}");
        assert_eq!(problems[0].severity(), ProblemSeverity::Warning);
    }
}

/// Excel writes the sort of a sheet's filter inside the filter.
fn sorted(conditions: &str) -> (Vec<SortedColumn>, Vec<ProblemCode>) {
    let (filter, problems) = filtered(&format!(
        r#"<sortState caseSensitive="1">{conditions}</sortState>"#
    ));
    assert_eq!(filter.condition_count, 0, "a sort hides no rows");
    (filter.sort.unwrap().keys, problems)
}

#[test]
fn reads_the_keys_of_a_sort() {
    let (keys, problems) = sorted(
        r#"<sortCondition ref="C2:C9" descending="1"/>
           <sortCondition ref="B2:B9" customList="low,high"/>
           <sortCondition ref="D2:D9" sortBy="fontColor" dxfId="0"/>"#,
    );

    assert_eq!(problems, []);
    let shown: Vec<_> = keys
        .iter()
        .map(|key| (key.column.index(), to_json(&key.by), key.is_descending))
        .collect();
    let by = |json: &str| to_json(&from_json::<SortBy>(json).expect(json));
    assert_eq!(
        shown,
        [
            (2, by(r#"{"value":{"isCaseSensitive":true}}"#), true),
            (
                1,
                by(r#"{"value":{"isCaseSensitive":true,"customList":["low","high"]}}"#),
                false
            ),
            (3, by(r##"{"fontColor":{"color":"#ff0000"}}"##), false),
        ]
    );
}

#[test]
fn a_sort_with_an_unreadable_key_has_no_keys_at_all() {
    let (keys, problems) = sorted(
        r#"<sortCondition ref="B2:B9"/>
           <sortCondition ref="C2:C9" sortBy="icon" iconSet="3Arrows" iconId="1"/>"#,
    );

    assert!(keys.is_empty());
    assert_eq!(problems, [ProblemCode::ContentNotRead]);
}
