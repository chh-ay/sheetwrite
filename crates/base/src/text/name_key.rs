/// The same for all spellings of the name of a table, a column or a defined name. `Maße`
/// and `Masse` are one name, as recorded in Excel 16.0 (build 20625).
#[must_use]
pub fn name_key(name: &str) -> String {
    name.to_uppercase()
}

/// Whether both have the same [`name_key`], without making the keys.
#[must_use]
pub fn is_same_name(one: &str, other: &str) -> bool {
    if one.is_ascii() && other.is_ascii() {
        return one.eq_ignore_ascii_case(other);
    }

    let upper = one.chars().flat_map(char::to_uppercase);
    upper.eq(other.chars().flat_map(char::to_uppercase))
}
