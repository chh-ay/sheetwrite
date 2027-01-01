//! Runs on develop and on the PR. Prints what each file becomes.

use std::time::Instant;

use sheetwrite_base::{Area, CellPos, Col, Row};

use super::{formula, load, problems, read, shown, write_workbook_with, Extras, MAIN};

const HEADER: &str = "<row r=\"1\"><c r=\"A1\" t=\"str\"><v>Item</v></c>\
     <c r=\"B1\" t=\"str\"><v>Count</v></c><c r=\"D1\"><f>SUM(T[Count])</f></c>\
     <c r=\"E1\"><f>ROWS(T)</f></c></row>\
     <row r=\"2\"><c r=\"A2\" t=\"str\"><v>a</v></c><c r=\"B2\"><v>3</v></c></row>\
     <row r=\"3\"><c r=\"A3\" t=\"str\"><v>b</v></c><c r=\"B3\"><v>4</v></c></row>";

fn table(attributes: &str, inside: &str, first: &str, second: &str) -> String {
    format!(
        "<table xmlns=\"{MAIN}\" id=\"1\" name=\"T\" displayName=\"T\" {attributes}>{inside}\
         <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"{first}\"/>\
         <tableColumn id=\"2\" name=\"{second}\"/></tableColumns></table>"
    )
}

#[test]
fn probe_what_goes_without_a_word() {
    use sheetwrite_document::{DocumentObject, ObjectScope, ObjectType};
    let filter = |inside: &str| format!("<autoFilter ref=\"A1:B3\">{inside}</autoFilter>");
    let long = format!("totalsRowLabel=\"{}\"", "l".repeat(40_000));
    let plain = |inside: &str| {
        format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"T\" displayName=\"T\" ref=\"A1:B3\">{inside}\
             <tableColumns count=\"2\"><tableColumn id=\"1\" name=\"Item\" @/>\
             <tableColumn id=\"2\" name=\"Count\"/></tableColumns><tableStyleInfo name=\"{}\"/></table>",
            if inside == "style" { "s".repeat(40_000) } else { "TableStyleLight1".to_owned() }
        )
    };
    let sound = "<filterColumn colId=\"1\"><filters><filter val=\"3\"/></filters></filterColumn>";
    let sort = |area: &str| format!("<sortState ref=\"A2:B3\"><sortCondition ref=\"{area}\"/></sortState>");
    let cases = [
        ("usual", plain("").replace('@', "")),
        ("filter of column 1", plain(&filter(sound)).replace('@', "")),
        ("filter of column 9", plain(&filter(&sound.replace("colId=\"1\"", "colId=\"9\""))).replace('@', "")),
        ("sort by B", plain(&sort("B2:B3")).replace('@', "")),
        ("sort by Z", plain(&sort("Z2:Z3")).replace('@', "")),
        ("long label", plain("").replace('@', &long)),
        ("long style", plain("style").replace('@', "")),
    ];
    let names = "<definedName name=\"Seen\" comment=\"Prices of 2026\">Sheet1!$B$2</definedName>\
        <definedName name=\"Secret\" hidden=\"1\">Sheet1!$B$3</definedName>";
    for (what, table) in cases {
        let extras = Extras { names, table: Some(&table), ..Extras::default() };
        let file = write_workbook_with(&[HEADER, ""], &extras);
        let opened = match read(file.clone(), 1_000_000) {
            Ok(opened) => opened,
            Err(error) => {
                println!("PROBE silent | {what} | REFUSED {error:?}");
                continue;
            }
        };
        let told: Vec<_> = opened.problems().flatten().map(|one| one.message.clone()).collect();
        let (store, attached) = load(file);
        let table = store.sheet_objects(attached.sheets[0], "table").unwrap_or_default();
        println!("PROBE silent | {what} | reader {told:?}, engine {:?} | {}", problems(&attached), table.chars().take(700).collect::<String>());
        if what == "usual" {
            for object in store.document().objects().iter(&ObjectScope::Workbook, ObjectType::DefinedName) {
                if let DocumentObject::DefinedName(name) = object {
                    println!("PROBE silent | name {} hidden {} comment {:?}", name.name.as_str(), name.is_hidden, name.comment);
                }
            }
        }
    }
}

fn outcome(rows: &str, names: &str, table: Option<&str>, look_at: &[(usize, usize)]) -> String {
    let extras = Extras {
        names,
        table,
        ..Extras::default()
    };
    let file = write_workbook_with(&[rows, "<row r=\"1\"><c r=\"A1\"><v>5</v></c></row>"], &extras);
    if let Err(error) = read(file.clone(), 1_000_000) {
        return format!("REFUSED {error:?}");
    }

    let (store, attached) = load(file);
    let sheet = attached.sheets[0];
    let cells: Vec<_> = look_at
        .iter()
        .map(|&(row, column)| {
            let text = formula(&store, sheet, row, column).unwrap_or_default();
            format!("{text} -> {}", shown(&store, sheet, row, column))
        })
        .collect();
    format!("{cells:?} problems {:?}", problems(&attached))
}

#[test]
fn probe_tables() {
    let long = "x".repeat(256);
    let cases = [
        ("usual", table("ref=\"A1:B3\"", "", "Item", "Count")),
        ("header only", table("ref=\"A1:B1\"", "", "Item", "Count")),
        (
            "header and totals, no data",
            table("ref=\"A1:B2\" totalsRowCount=\"1\"", "", "Item", "Count"),
        ),
        ("sharp s", table("ref=\"A1:B3\"", "", "Maße", "MASSE")),
        ("ae", table("ref=\"A1:B3\"", "", "Æ", "ae")),
        ("two ways to write e", table("ref=\"A1:B3\"", "", "é", "e\u{301}")),
        ("wide and narrow", table("ref=\"A1:B3\"", "", "Ａ", "a")),
        ("kana", table("ref=\"A1:B3\"", "", "あ", "ア")),
        ("superscript", table("ref=\"A1:B3\"", "", "m²", "m2")),
        ("zero width", table("ref=\"A1:B3\"", "", "ab", "a\u{200B}b")),
        ("soft hyphen", table("ref=\"A1:B3\"", "", "ab", "a\u{AD}b")),
        ("hyphen", table("ref=\"A1:B3\"", "", "co-op", "coop")),
        ("line break and space", table("ref=\"A1:B3\"", "", "a&#10;b", "a b")),
        ("blank column name", table("ref=\"A1:B3\"", "", "Item", "")),
        ("256 characters", table("ref=\"A1:B3\"", "", "Item", &long)),
        (
            "filter of a column that isn't there",
            table(
                "ref=\"A1:B3\"",
                "<autoFilter ref=\"A1:B3\"><filterColumn colId=\"7\"><filters><filter val=\"a\"/>\
                 </filters></filterColumn></autoFilter>",
                "Item",
                "Count",
            ),
        ),
        (
            "sorted by a column that isn't there",
            table(
                "ref=\"A1:B3\"",
                "<sortState ref=\"A2:B3\"><sortCondition ref=\"H2:H3\"/>\
                 <sortCondition ref=\"A2:A3\"/></sortState>",
                "Item",
                "Count",
            ),
        ),
        (
            "filter without a header",
            table(
                "ref=\"A1:B3\" headerRowCount=\"0\"",
                "<autoFilter ref=\"A1:B3\"><filterColumn colId=\"0\"><filters><filter val=\"a\"/>\
                 </filters></filterColumn></autoFilter>",
                "Item",
                "Count",
            ),
        ),
    ];
    for (what, xml) in cases {
        println!("PROBE table | {what} | {}", outcome(HEADER, "", Some(&xml), &[(0, 3), (0, 4)]));
    }
}

#[test]
fn probe_names() {
    let used = |name: &str| format!("<row r=\"1\"><c r=\"A1\"><v>7</v></c><c r=\"B1\"><f>{name}+0</f></c></row>");
    let one = |name: &str, target: &str| {
        format!("<definedName name=\"{name}\">{target}</definedName>")
    };
    let fixed = "Sheet1!$A$1";
    let long = "n".repeat(256);
    for name in [
        "Rate", "R", "C", "RC", "r1c1", "R2", "A1", "XFE1", "a b", "x-y", "1a", "a?b", "a.b", "_x", "\\a", "\\",
        "TRUE", "é", "e\u{301}", "€a", "a€", "½", "a\u{200D}b", "ª", "A1.5", "R1C1.x", long.as_str(),
    ] {
        println!("PROBE name | {name:.12} | {}", outcome(&used(name), &one(name, fixed), None, &[(0, 1)]));
    }

    for target in [
        "Gone!$A$1", "Gone!$A$1*2", "#REF!", "#REF!$A$1", "Sheet1!#REF!", "Sheet2!$A$1", "'Sheet2'!$A$1",
        "Sheet1!$A:$A", "Sheet1!$A$1:$C$900000", "Sheet1!A1", "Sheet1!$A$1,Sheet2!$A$1", "Other*2", "N*2",
        "[1]Annual!$A$1", "[9]Annual!$A$1", "SUM(", "MYMACRO(1)", "\"a\"", "{1,2;3,4}", "T[Count]", "SUM(T[Count])",
        "LAMBDA(x,x+1)", "INDIRECT(\"A1\")",
    ] {
        println!("PROBE target | {target} | {}", outcome(&used("N"), &one("N", target), None, &[(0, 1)]));
    }

    let two = |first: &str, second: &str| {
        format!("{}{}", one(first, "Sheet1!$A$1"), one(second, "Sheet2!$A$1"))
    };
    for (first, second) in [("Rate", "RATE"), ("Maße", "MASSE"), ("Æ", "ae"), ("é", "e\u{301}"), ("Ａ1x", "A1x")] {
        println!("PROBE two names | {first}, {second} | {}", outcome(&used(first), &two(first, second), None, &[(0, 1)]));
    }

    let shared = table("ref=\"A1:B3\"", "", "Item", "Count");
    for (what, names) in [
        ("workbook name like the table", one("t", fixed)),
        ("sheet name like the table", "<definedName name=\"t\" localSheetId=\"1\">Sheet1!$B$2</definedName>".to_owned()),
        ("name reads the table", one("N", "SUM(T[Count])")),
        ("name of an unknown sheet", "<definedName name=\"N\" localSheetId=\"9\">Sheet1!$B$2</definedName>".to_owned()),
        ("empty name", "<definedName name=\"\">Sheet1!$B$2</definedName>".to_owned()),
        ("empty target", "<definedName name=\"N\"></definedName>".to_owned()),
    ] {
        println!("PROBE name and table | {what} | {}", outcome(HEADER, &names, Some(&shared), &[(0, 3), (0, 4)]));
    }
}

#[test]
fn probe_growth() {
    for count in [5_000, 10_000, 20_000] {
        let names: String = (1..=count)
            .map(|row| format!("<definedName name=\"N_{row}\">Sheet1!$A$1*{row}</definedName>"))
            .collect();
        let file = write_workbook_with(
            &["<row r=\"1\"><c r=\"A1\"><v>2</v></c><c r=\"B1\"><f>N_7</f></c></row>"],
            &Extras { names: &names, ..Extras::default() },
        );
        let start = Instant::now();
        let loaded = load(file);
        println!("PROBE growth | {count} names | {} ms", start.elapsed().as_millis());
        drop(loaded);
    }

    for count in [2_000, 4_000, 8_000] {
        let columns: String = (1..=count)
            .map(|at| {
                format!(
                    "<tableColumn id=\"{at}\" name=\"C{at}\"><calculatedColumnFormula>T[[#This Row],[C1]]*2\
                     </calculatedColumnFormula></tableColumn>"
                )
            })
            .collect();
        let place = |column| CellPos { row: Row::new(0).unwrap(), col: Col::new(column).unwrap() };
        let last = Area::new(place(0), place(count - 1));
        let xml = format!(
            "<table xmlns=\"{MAIN}\" id=\"1\" name=\"T\" displayName=\"T\" ref=\"{}\" headerRowCount=\"0\">\
             <tableColumns count=\"{count}\">{columns}</tableColumns></table>",
            last_as_text(last)
        );
        let file = write_workbook_with(
            &["<row r=\"1\"><c r=\"A1\"><v>2</v></c></row>"],
            &Extras { table: Some(&xml), ..Extras::default() },
        );
        let start = Instant::now();
        let loaded = load(file);
        println!("PROBE growth | {count} columns with formulas | {} ms", start.elapsed().as_millis());
        drop(loaded);
    }
}

fn last_as_text(area: Area) -> String {
    let mut text = String::new();
    sheetwrite_base::a1_notation::write_area(area, &mut text);
    text
}
