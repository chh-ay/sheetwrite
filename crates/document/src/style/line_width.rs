use crate::record::decimal_number;

decimal_number! {
    /// In points, up to the widest line that Excel draws.
    LineWidth, 0.0..=1_584.0
}
