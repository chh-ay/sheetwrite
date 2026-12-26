use sheetwrite_document::address::ColumnId;
use sheetwrite_document::address::ColumnName;
use sheetwrite_document::query::QueryColumn;
use sheetwrite_document::query::QueryColumnType;

use super::{Column, ColumnParts, ColumnValues, MixedParts};
use crate::buffers::TextParts;
use crate::mixed::ERROR_TAG;

#[test]
fn a_mixed_error_and_its_row_record_must_name_the_same_code() {
    let parts = |index: u32| ColumnParts {
        column: QueryColumn {
            id: ColumnId::new("mixed").unwrap(),
            name: ColumnName::new("Mixed").unwrap(),
            column_type: QueryColumnType::Mixed,
        },
        values: ColumnValues::Mixed(MixedParts {
            tags: vec![ERROR_TAG],
            indexes: vec![index],
            numbers: Vec::new(),
            logical: Vec::new(),
            texts: TextParts {
                bytes: Vec::new(),
                offsets: vec![0],
            },
            dates: Vec::new(),
            date_times: Vec::new(),
        }),
        valid: vec![0],
        errors: vec![(0, 1)],
        error_codes: vec!["first".to_owned(), "second".to_owned()],
    };

    assert!(Column::from_parts(parts(1), 1).is_ok());
    assert_eq!(Column::from_parts(parts(0), 1).unwrap_err().code, "shape");
}
