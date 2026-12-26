use super::{FoundSheets, SheetNames};
use sheetwrite_base::sheet_name_key;
use sheetwrite_document::SheetId;

#[test]
fn a_formula_names_the_sheets_that_it_reads() {
    let names = [("Own", 0), ("It's data", 1), ("Other", 2)];
    let places = names.map(|(name, place)| (sheet_name_key(name), place));
    let ids = ["own", "data", "other"].map(|id| SheetId::new(id).unwrap());
    let sheets = SheetNames {
        places: &places.into_iter().collect(),
        ids: &ids,
        own: 0,
    };

    for (formula, expected, may_be_any) in [
        ("", vec![], false),
        ("$A$2", vec!["own"], false),
        ("'It''s data'!$A$2", vec!["data"], false),
        (
            "(OTHER!$A$1:$A$3,'It''s data'!B2)",
            vec!["data", "other"],
            false,
        ),
        ("Gone!A1", vec![], false),
        ("[1]Other!A1", vec![], false),
        ("[0]!Rates", vec![], true),
        ("Rates", vec![], true),
        ("Own:Other!A1", vec![], true),
    ] {
        let mut found = FoundSheets::default();
        found.add_formula(formula, sheets);

        let named: Vec<_> = found.found.iter().map(SheetId::as_str).collect();
        assert_eq!(
            (named, found.may_be_any),
            (expected, may_be_any),
            "{formula}"
        );
    }
}
