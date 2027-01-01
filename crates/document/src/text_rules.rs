/// Excel's longest formula, and so the longest list of areas. Everybody else takes
/// it from `Formula::UNITS_MAX`; `Formula` rests on addresses, which need it too.
pub(crate) const FORMULA_UNITS_MAX: usize = 8_192;

/// Lengths count UTF-16 units, as Excel does.
#[inline]
#[must_use]
pub fn is_within(text: &str, units_max: usize) -> bool {
    text.len() <= units_max || text.encode_utf16().count() <= units_max
}

/// Queries whose names differ only in case are the same query.
pub(crate) fn folded(name: &str) -> String {
    name.to_lowercase()
}
