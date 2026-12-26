//! Parts that go from one file to the next without anybody reading them: a chart that has
//! something unknown, a diagram, macros. No message names their targets, because a path can name a
//! person.

mod read;
mod write;

use sheetwrite_document::{ContentRefusal, Loss, ProblemCode, SealedLink, SealedTarget, ShortText};

pub(crate) use self::read::Sealer;
pub(crate) use self::write::shared_target;
pub(crate) use self::write::Written;
use crate::error::Error;

#[derive(Debug)]
pub(crate) enum NotSealed {
    /// A part is missing or broken, or a link names something that no file can have.
    Damaged,
    /// It leads to cells or tables, which every save writes anew.
    LeadsToCells,
    TooLarge,
}

impl From<Error> for NotSealed {
    /// Only this content is lost, so what exactly is wrong with it helps nobody.
    fn from(_: Error) -> Self {
        Self::Damaged
    }
}

impl From<ContentRefusal> for NotSealed {
    fn from(refusal: ContentRefusal) -> Self {
        match refusal {
            ContentRefusal::WrongId => Self::Damaged,
            ContentRefusal::TooManyBytes => Self::TooLarge,
        }
    }
}

impl NotSealed {
    pub(crate) const fn loss(&self) -> Loss<'static> {
        let reason = match self {
            Self::Damaged => "Content of the file is damaged. It was left out.",
            Self::LeadsToCells => {
                "Content of the file refers to a sheet or a table in a way that can't be kept. It \
                 was left out."
            }
            Self::TooLarge => "Content of the file is too large to be kept. It was left out.",
        };
        (ProblemCode::ContentNotRead, reason)
    }
}

const fn target_part(link: &SealedLink) -> Option<&ShortText> {
    match &link.target {
        SealedTarget::Part(name) => Some(name),
        SealedTarget::Place(_) | SealedTarget::Outside(_) => None,
    }
}

#[cfg(test)]
mod tests;
