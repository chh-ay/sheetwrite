use crate::{name_key, same_name, sheet_name_key};

/// `packages/core/test/name-key.test.ts` reads the same file.
const PAIRS: &str = include_str!("../../../test/fixtures/excel-names/pairs.tsv");

#[test]
fn recorded_pairs_are_the_same_name_where_excel_says_so() {
    let mut count = 0;
    for line in PAIRS.lines().skip(1) {
        let mut fields = line.split('\t');
        let mut next = || fields.next().unwrap();
        let (one, other, as_names, as_sheets) = (next(), next(), next(), next());
        count += 1;

        assert_eq!(same_name(one, other), as_names == "same", "{line}");
        assert_eq!(
            name_key(one) == name_key(other),
            as_names == "same",
            "{line}"
        );
        if as_sheets != "not recorded" {
            let is_same = sheet_name_key(one) == sheet_name_key(other);
            assert_eq!(is_same, as_sheets == "same", "{line}");
        }
    }

    assert_eq!(count, 28);
}

#[test]
fn a_sheet_of_another_workbook_is_found_without_its_folder() {
    let whole = sheet_name_key(r"C:\Reports\[Budget.xlsx]Annual");
    assert_eq!(whole, sheet_name_key("[BUDGET.xlsx]annual"));
}
