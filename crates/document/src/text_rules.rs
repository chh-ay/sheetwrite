/// Lengths count UTF-16 units, as JavaScript and Excel do.
pub(crate) fn is_within(text: &str, units_max: usize) -> bool {
    text.len() <= units_max || text.encode_utf16().count() <= units_max
}

/// What an id may be: one line of visible text of at most `units_max` units,
/// without white space at an end.
pub(crate) fn is_id(text: &str, units_max: usize) -> bool {
    !text.is_empty()
        && text.trim() == text
        && !text.contains(char::is_control)
        && is_within(text, units_max)
}

/// Names that differ only in case are the same name.
pub(crate) fn folded(name: &str) -> String {
    name.to_lowercase()
}
