use sheetwrite_document::{Problem, ProblemCode};
use sheetwrite_xlsx::{Unread, UnreadKind};

/// The document has no place for these, so a new file won't have them.
pub(super) fn unread_problems(unread: &Unread) -> impl Iterator<Item = Problem> + '_ {
    let more = (unread.more() > 0).then(|| {
        let message = "Other details in the file can't be read here.";
        Problem::new(ProblemCode::ContentNotRead, message).in_places(unread.more())
    });

    let each = unread.kinds().iter().map(|kind| {
        let UnreadKind {
            parent,
            name,
            is_attribute,
            count,
        } = kind;
        let message = if *is_attribute {
            format!("The setting {name} of <{parent}> can't be read here.")
        } else {
            format!("The element <{name}> in <{parent}> can't be read here.")
        };
        Problem::new(ProblemCode::ContentNotRead, message).in_places(*count)
    });
    each.chain(more)
}
