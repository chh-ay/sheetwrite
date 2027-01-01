//! `<table>.<version>.tbl.xml`: which files hold a table's columns, and how they are packed
//! ([MS-XLDM] 2.5).

use sheetwrite_document::StoredColumnType;

pub(super) mod classes;
pub(super) mod read;
mod words;
pub(super) mod write;

/// Excel stores currency as whole numbers of ten-thousandths.
pub(super) const UNITS_OF_CURRENCY: f64 = 10_000.0;

/// The bit of `Settings` that a calculated column has.
const CALCULATED: u32 = 2048;

/// The type of a number in OLE DB ([MS-XLDM] 2.5.2.21).
const fn column_type(number: u32) -> StoredColumnType {
    match number {
        2 | 3 | 20 => StoredColumnType::WholeNumber,
        6 => StoredColumnType::Currency,
        7 => StoredColumnType::Date,
        11 => StoredColumnType::Logical,
        130 => StoredColumnType::Text,
        _ => StoredColumnType::Decimal,
    }
}

pub(super) const fn type_number(column_type: StoredColumnType) -> u8 {
    match column_type {
        StoredColumnType::Text => 130,
        StoredColumnType::WholeNumber => 20,
        StoredColumnType::Decimal => 5,
        StoredColumnType::Currency => 6,
        StoredColumnType::Date => 7,
        StoredColumnType::Logical => 11,
    }
}
