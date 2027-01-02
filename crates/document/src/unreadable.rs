use crate::problem::{Problem, ProblemCode};
use crate::record::RecordError;
use crate::style::place_in_style;

/// `place` holds something else than `form`, or something is wrong inside it. `code` is for
/// what has no code of its own.
pub(crate) fn unreadable(
    code: ProblemCode,
    place: &str,
    form: &str,
    error: &RecordError,
) -> Problem {
    let invalid = |message: String| Problem::new(code, message);
    let at = |field: &str| {
        let is_joined = field.is_empty() || field.starts_with('[');
        let separator = if is_joined { "" } else { "." };
        format!("{place}{separator}{field}")
    };

    match error {
        RecordError::NotJson => invalid("The text is not JSON.".to_owned()),
        RecordError::NotLoaded => {
            let message = format!("{place} needs code that isn't loaded yet.");
            Problem::new(ProblemCode::CodeNotLoaded, message)
        }
        RecordError::MissingField(field) => invalid(format!("{} is missing.", at(field))),
        RecordError::InvalidField(field) if field.is_empty() => {
            invalid(format!("{place} is not {form}."))
        }
        RecordError::InvalidField(field) => invalid(format!(
            "{} has a value that isn't allowed there, or is there twice.",
            at(field)
        )),
        RecordError::Explained { field, reason } => invalid(format!("{} {reason}.", at(field))),
        RecordError::InvalidAddress {
            field,
            error: reason,
        } => Problem::new(
            ProblemCode::InvalidAddress,
            format!("{}: {reason}", at(field)),
        )
        .with_hint(reason.hint()),
        RecordError::TooManyEntries { field, count_max } => {
            invalid(format!("{} has more than {count_max} entries.", at(field)))
        }
        RecordError::UnknownField { field, known } => {
            let name = field.rsplit('.').next().unwrap_or(field);
            let in_style = place_in_style(name).filter(|_| known.contains(&"font"));
            let hint = in_style.map_or_else(
                || format!("The fields there are {}.", known.join(", ")),
                |place| format!("In a style, it is {place}."),
            );
            Problem::new(
                ProblemCode::UnknownField,
                format!("{} doesn't exist.", at(field)),
            )
            .with_hint(hint)
        }
    }
}
