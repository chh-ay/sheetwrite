/// The same for all spellings of the name of a table, a column or a defined name. `Maße`
/// and `Masse` are one name, as recorded in Excel 16.0 (build 20625).
#[must_use]
pub fn name_key(name: &str) -> String {
    name.to_uppercase()
}
