/// Lengths count UTF-16 units, as JavaScript and Excel do.
pub(crate) fn is_within(text: &str, units_max: usize) -> bool {
    text.len() <= units_max || text.encode_utf16().count() <= units_max
}
