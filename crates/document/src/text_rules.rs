/// Lengths count UTF-16 units, as JavaScript and Excel do.
#[inline]
#[must_use]
pub fn is_within(text: &str, units_max: usize) -> bool {
    text.len() <= units_max || text.encode_utf16().count() <= units_max
}

/// Queries whose names differ only in case are the same query.
pub(crate) fn folded(name: &str) -> String {
    name.to_lowercase()
}
