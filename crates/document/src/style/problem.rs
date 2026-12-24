//! What is wrong with a style that someone wrote, and what is allowed there. It loads with
//! every workbook, so it doesn't use the texts for edits, which come later.

use super::place_in_style;
use crate::record::RecordError;

#[must_use]
pub fn style_problem(error: &RecordError) -> String {
    let field = error.field().unwrap_or_default();
    let name = field.rsplit('.').next().unwrap_or(field);

    let (is_wrong, help) = match error {
        RecordError::NotJson => return "The style is not JSON.".to_owned(),
        RecordError::MissingField(_) => ("is missing", allowed_at(field, name)),
        RecordError::UnknownField { known, .. } => (
            "doesn't exist",
            place_in_style(name)
                .filter(|_| known.contains(&"font"))
                .map_or_else(
                    || ["The fields there are ", &known.join(", ")].concat(),
                    |place| ["In a style, it is ", place].concat(),
                ),
        ),
        RecordError::TooManyEntries { .. }
        | RecordError::InvalidField(_)
        | RecordError::InvalidAddress { .. }
        | RecordError::Explained { .. }
        | RecordError::NotLoaded => (
            "has a value that isn't allowed there",
            allowed_at(field, name),
        ),
    };

    let dot = if field.is_empty() { "" } else { "." };
    ["style", dot, field, " ", is_wrong, ". ", &help, "."].concat()
}

/// What the properties can hold, by the last part of their path.
const ALLOWED: &[(&str, &str)] = &[
    ("size", "a number of points from 1 to 409.55"),
    ("name", "a text of 1 to 31 characters"),
    ("color", COLOR),
    ("solid", COLOR),
    ("lineColor", COLOR),
    ("backgroundColor", COLOR),
    ("numberFormat", r#"{"code":"0.00"} or {"builtIn":10}"#),
    ("code", "a text of 1 to 255 characters"),
    (
        "underline",
        "none, single, double, singleAccounting or doubleAccounting",
    ),
    (
        "horizontal",
        "general, left, center, right, fill, justify, centerAcrossSelection or distributed",
    ),
    ("vertical", "top, center, bottom, justify or distributed"),
    ("rotation", r#"{"degrees":45} or {"stacked":true}"#),
    ("degrees", "a whole number from -90 to 90"),
    ("indent", "a whole number from 0 to 250"),
    ("tint", "a number from -1 to 1"),
    (
        "fill",
        r##"{"solid":"#ffff00"}, or an object with pattern, gradient or none"##,
    ),
    (
        "stops",
        "a list of 1 to 256 objects with position and color",
    ),
];
const COLOR: &str = r##"a color such as "#4472c4" or {"theme":"accent1","tint":0.4}"##;
const BORDER: &str =
    "an object such as {\"style\":\"thin\",\"color\":\"#4472c4\"}, where style is none, \
                      hair, thin, medium, thick, double, dotted, dashed, dashDot, dashDotDot, \
                      mediumDashed, mediumDashDot, mediumDashDotDot or slantDashDot";

/// What `field`, whose last part is `name`, can hold.
fn allowed_at(field: &str, name: &str) -> String {
    let listed = ALLOWED.iter().find(|(property, _)| *property == name);
    let allowed = match listed {
        Some((_, allowed)) => allowed,
        None if field.starts_with("borders.") => BORDER,
        None => "true or false, a number or an object, as the type Style says",
    };

    ["It can be ", allowed].concat()
}

#[cfg(test)]
mod tests;
