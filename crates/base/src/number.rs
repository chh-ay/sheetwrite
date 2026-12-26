//! Numbers: safe conversions, and Excel's 15 digits.

pub(crate) mod excel_decimal;
#[cfg(test)]
mod excel_decimal_tests;
pub mod number_conversion;
pub(crate) mod number_key;

pub use excel_decimal::excel_decimal;
pub use excel_decimal::ExcelDecimal;
pub use number_key::NumberKey;
