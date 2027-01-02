/// An entry of a file of our own. Only this type knows how one is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryName {
    Head,
    /// By the places of the sheet and of the block in the head's lists.
    Cells {
        sheet: u32,
        block: u32,
    },
    /// The lists of objects that come apart, from 0.
    Objects(u32),
}

const HEAD: &str = "sheetwrite/head.json";
const CELLS: &str = "sheetwrite/cells/";
const OBJECTS: &str = "sheetwrite/objects/";

impl EntryName {
    #[must_use]
    pub fn to_text(self) -> String {
        match self {
            Self::Head => HEAD.to_owned(),
            Self::Cells { sheet, block } => format!("{CELLS}{sheet}/{block}"),
            Self::Objects(place) => format!("{OBJECTS}{place}"),
        }
    }

    /// `None` for any other text, also for another spelling of a number.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let name = if text == HEAD {
            Self::Head
        } else if let Some(places) = text.strip_prefix(CELLS) {
            let (sheet, block) = places.split_once('/')?;
            Self::Cells {
                sheet: sheet.parse().ok()?,
                block: block.parse().ok()?,
            }
        } else {
            Self::Objects(text.strip_prefix(OBJECTS)?.parse().ok()?)
        };
        (name.to_text() == text).then_some(name)
    }
}
