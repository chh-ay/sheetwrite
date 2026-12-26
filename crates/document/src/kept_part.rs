//! What a workbook carries along from a file and never reads.

use crate::contents::ContentId;
use crate::ids::{ObjectId, ObjectScope};
use crate::link::ADDRESS_UNITS_MAX;
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::record::{checked_list, checked_text, choice, one_of, record};
use crate::short_text::ShortText;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

const PART_COUNT_MAX: usize = 1_000;
const LINK_COUNT_MAX: usize = 1_000;

checked_text! {
    /// No report shows it: a path can name a person.
    KeptAddress: |address: &str| !address.is_empty() && is_within(address, ADDRESS_UNITS_MAX)
}

one_of! {
    /// `LinkTarget` takes what a person may type; this is what a file already had.
    SealedTarget {
        /// The name of a part of the same piece.
        Part(ShortText) = "part",
        /// In this workbook, such as `#Sheet2!A1`.
        Place(KeptAddress) = "place",
        /// Nothing ever opens it.
        Outside(KeptAddress) = "outside",
    }
}

record! {
    SealedLink {
        /// It never changes, because bytes name it, also those of another part.
        id: ShortText = "id",
        kind: ShortText = "kind",
        target: SealedTarget = "target",
    }
}

checked_list! {
    SealedLinks of SealedLink, up to LINK_COUNT_MAX, if have_own_ids
}

fn have_own_ids(links: &[SealedLink]) -> bool {
    are_different(links.iter().map(|link| link.id.as_str()))
}

record! {
    SealedPart {
        /// Only a name inside the piece: a saved file can have another one.
        name: ShortText = "name",
        content_type: ShortText = "contentType",
        content: ContentId = "content",
        links: SealedLinks = "links",
    }
}

checked_list! {
    /// Each part stands here once, so links can go round in a circle.
    SealedParts of SealedPart, up to PART_COUNT_MAX, if have_own_names
}

fn have_own_names(parts: &[SealedPart]) -> bool {
    are_different(parts.iter().map(|part| part.name.as_str()))
}

fn are_different<'t>(texts: impl Iterator<Item = &'t str>) -> bool {
    let mut sorted: Vec<_> = texts.collect();
    sorted.sort_unstable();
    sorted.windows(2).all(|pair| pair[0] != pair[1])
}

record! {
    SealedPiece {
        content: ContentId = "content",
        links: SealedLinks = "links",
        /// All that the links lead to, directly or through each other.
        parts: SealedParts = "parts",
    }
}

impl SealedPiece {
    pub(crate) fn content_ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        let parts = self.parts.as_slice().iter().map(|part| part.content);
        parts.chain([self.content])
    }

    /// Whether each link that names a part finds it. `own_name` is that of the piece itself.
    pub(crate) fn is_whole(&self, own_name: Option<&ShortText>) -> bool {
        let parts = self.parts.as_slice();
        let links = parts.iter().flat_map(|part| part.links.as_slice());
        links
            .chain(self.links.as_slice())
            .all(|link| match &link.target {
                SealedTarget::Part(name) => {
                    own_name == Some(name) || parts.iter().any(|part| part.name == *name)
                }
                SealedTarget::Place(_) | SealedTarget::Outside(_) => true,
            })
    }
}

choice! {
    PartOwner {
        File = "file",
        Workbook = "workbook",
        Sheet = "sheet",
    }
}

one_of! {
    /// Where the file has the relationship to a part.
    KeptPlace {
        Owner(PartOwner) = "owner",
        Table(ObjectId) = "table",
    }
}

record! {
    /// Only a file brings one. A part that the document has a type for is never one.
    KeptPart changed by field {
        id: ObjectId = "id",
        place: KeptPlace = "place",
        kind: ShortText = "kind",
        name: ShortText = "name",
        content_type: ShortText = "contentType",
        piece: SealedPiece = "piece",
        /// By which pivot tables name their cache, `cacheId` in the workbook.
        cache_number: Option<u32> = "cacheNumber",
    }
}

impl FollowsCells for KeptPart {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}

#[cfg(test)]
mod tests;
