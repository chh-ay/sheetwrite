use crate::record::checked_text;
use crate::sheet_object_id::is_within;

const CODE_UNITS_MAX: usize = 8_192;

checked_text! {
    /// Excel's format code, such as `"$#,##0.00"`.
    NumberFormatCode: |code: &str| !code.is_empty() && is_within(code, CODE_UNITS_MAX)
}
