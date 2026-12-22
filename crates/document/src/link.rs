use crate::areas::Areas;
use crate::change::{SheetArea, SheetId};
use crate::moved_cells::{AfterMove, MovedCells};
use crate::record::{record, write_string, Fields, Input, ObjectWriter, Record};
use crate::sheet_object_id::{is_within, SheetObjectId};

const ADDRESS_UNITS_MAX: usize = 2_048;
const DISPLAY_UNITS_MAX: usize = 32_767;

/// An `http:`, `https:` or `mailto:` address that names no user or password and
/// hides no control character. The browser checks it again before it opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAddress(Box<str>);

impl WebAddress {
    #[must_use]
    pub fn new(address: &str) -> Option<Self> {
        let is_plain = address.trim() == address
            && !address.contains(char::is_control)
            && !holds_encoded_control_character(address)
            && is_within(address, ADDRESS_UNITS_MAX);

        (is_plain && (is_http(address) || is_mail(address))).then(|| Self(Box::from(address)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

fn after_scheme<'a>(address: &'a str, scheme: &str) -> Option<&'a str> {
    let (start, rest) = address.split_at_checked(scheme.len())?;
    start.eq_ignore_ascii_case(scheme).then_some(rest)
}

fn is_http(address: &str) -> bool {
    let Some(rest) = after_scheme(address, "http://").or_else(|| after_scheme(address, "https://"))
    else {
        return false;
    };

    // Browsers read a backslash as a slash.
    let host = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();

    !host.is_empty() && !host.contains(['@', ' '])
}

fn is_mail(address: &str) -> bool {
    let Some(rest) = after_scheme(address, "mailto:") else {
        return false;
    };

    let mailbox = rest.split('?').next().unwrap_or_default();

    // After two slashes comes a host, so there is no mailbox.
    !mailbox.is_empty()
        && !mailbox.starts_with("//")
        && !rest.contains(|character: char| character == '#' || character.is_whitespace())
}

fn holds_encoded_control_character(address: &str) -> bool {
    address.split('%').skip(1).any(|after| {
        let code = after
            .get(..2)
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        code.is_some_and(|byte| byte.is_ascii_control())
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Web(WebAddress),
    /// Unlike Excel's, it follows its cells.
    Cells(SheetArea),
    /// A defined name, as it was typed.
    Name(String),
    /// Its cells were deleted. The link stays, and is reported as a problem.
    Broken,
}

impl LinkTarget {
    const KINDS: [&str; 4] = ["web", "cells", "name", "broken"];
}

impl Record for LinkTarget {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &Self::KINDS);
        let web: Option<String> = fields.field("web");
        let cells: Option<SheetArea> = fields.field("cells");
        let name: Option<String> = fields.field("name");
        let is_broken: bool = fields.field("broken");

        let target = match (web, cells, name, is_broken) {
            (Some(address), None, None, false) => WebAddress::new(&address).map(Self::Web),
            (None, Some(area), None, false) => Some(Self::Cells(area)),
            (None, None, Some(typed), false) => (!typed.is_empty()).then_some(Self::Name(typed)),
            (None, None, None, true) => Some(Self::Broken),
            _ => None,
        };

        target.unwrap_or_else(|| {
            input.refuse();
            Self::Broken
        })
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Web(address) => object.string("web", address.as_str()),
            Self::Cells(area) => object.field("cells", area),
            Self::Name(name) => object.string("name", name),
            Self::Broken => object.field("broken", &true),
        }

        object.close();
    }
}

/// What a screen reader and the exported file call the link, at most as long
/// as a cell's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkLabel(Box<str>);

impl LinkLabel {
    #[must_use]
    pub fn new(label: &str) -> Option<Self> {
        let is_valid = is_within(label, DISPLAY_UNITS_MAX) && !label.contains('\0');
        is_valid.then(|| Self(Box::from(label)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

impl Record for LinkLabel {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(&input.string()).unwrap_or_else(|| {
            input.refuse();
            Self(Box::from(""))
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

record! {
    Link {
        id: SheetObjectId = "id",
        areas: Areas = "areas",
        target: LinkTarget = "target",
        label: Option<LinkLabel> = "label",
    }
}

impl Link {
    pub(crate) fn after_move(&self, sheet_id: &SheetId, moved: &MovedCells<'_>) -> AfterMove<Self> {
        let target = match &self.target {
            LinkTarget::Cells(cells) => moved
                .follow_reference(cells)
                .map_or(LinkTarget::Broken, LinkTarget::Cells),
            LinkTarget::Web(_) | LinkTarget::Name(_) | LinkTarget::Broken => self.target.clone(),
        };

        let is_same_target = target == self.target;
        let with_areas = |areas| Self {
            areas,
            target: target.clone(),
            ..self.clone()
        };

        match moved.follow_areas(sheet_id, &self.areas) {
            AfterMove::Same if is_same_target => AfterMove::Same,
            AfterMove::Same => AfterMove::Changed {
                on_own_sheet: Some(with_areas(self.areas.clone())),
                on_target_sheet: None,
            },
            changed @ (AfterMove::Changed { .. } | AfterMove::Refused) => changed.map(with_areas),
        }
    }
}

#[cfg(test)]
mod tests;
