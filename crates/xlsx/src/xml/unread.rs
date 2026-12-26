/// An ordinary file has a few; each takes memory.
const KINDS_MAX: usize = 100;

/// Prefixes of attributes that say nothing about a workbook.
const HELPER_PREFIXES: [&[u8]; 6] = [
    // Names and versions of the prefixes themselves.
    b"xmlns", b"mc",  // Whether white space counts, which `read_text` always keeps.
    b"xml", // Numbers with which programs find an object again when several people edit.
    b"xr",  // Measures that Excel takes from the fonts of the computer.
    b"x14ac", b"x15ac",
];

/// Attributes that repeat what the content says: how many entries a list has. `spans` says which
/// columns the cells of a row use.
const HINTS: [&[u8]; 3] = [b"count", b"uniqueCount", b"manualBreakCount"];

/// Something in a part that no code asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadKind {
    /// The element that has it.
    pub parent: String,
    pub name: String,
    pub is_attribute: bool,
    pub count: u32,
}

/// What a part has and no code asked for, each kind once. What it means is up to whoever opened
/// the file: one that keeps the old file loses nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Unread {
    kinds: Vec<UnreadKind>,
    more: u32,
}

impl Unread {
    #[must_use]
    pub fn kinds(&self) -> &[UnreadKind] {
        &self.kinds
    }

    /// How many more were found once the list was full.
    #[must_use]
    pub const fn more(&self) -> u32 {
        self.more
    }

    pub(crate) fn extend(&mut self, other: Self) {
        self.more = self.more.saturating_add(other.more);
        for kind in other.kinds {
            let UnreadKind {
                parent,
                name,
                is_attribute,
                count,
            } = kind;
            self.add(parent.as_bytes(), name.as_bytes(), is_attribute, count);
        }
    }

    #[cold]
    pub(super) fn add_element(&mut self, parent: &[u8], name: &[u8]) {
        self.add(local(parent), local(name), false, 1);
    }

    pub(super) fn add_attribute(&mut self, element: &[u8], name: &[u8]) {
        if !is_helper(name) {
            self.add(local(element), name, true, 1);
        }
    }

    #[cold]
    fn add(&mut self, parent: &[u8], name: &[u8], is_attribute: bool, count: u32) {
        let known = self.kinds.iter_mut().find(|kind| {
            kind.is_attribute == is_attribute
                && kind.name.as_bytes() == name
                && kind.parent.as_bytes() == parent
        });

        if let Some(kind) = known {
            kind.count = kind.count.saturating_add(count);
        } else if self.kinds.len() < KINDS_MAX {
            self.kinds.push(UnreadKind {
                parent: String::from_utf8_lossy(parent).into_owned(),
                name: String::from_utf8_lossy(name).into_owned(),
                is_attribute,
                count,
            });
        } else {
            self.more = self.more.saturating_add(count);
        }
    }
}

pub(super) fn is_helper(name: &[u8]) -> bool {
    // Every row of a file from Excel has these two.
    if matches!(name, b"spans" | b"x14ac:dyDescent") {
        return true;
    }

    match name.iter().position(|byte| *byte == b':') {
        Some(colon) => {
            // `xr2`, `xr3` and so on are later versions of `xr`.
            let prefix = &name[..colon];
            let digits = prefix.iter().rev().take_while(|byte| byte.is_ascii_digit());
            let family = &prefix[..prefix.len() - digits.count()];
            HELPER_PREFIXES.contains(&prefix) || HELPER_PREFIXES.contains(&family)
        }
        None => name == b"xmlns" || HINTS.contains(&name),
    }
}

fn local(name: &[u8]) -> &[u8] {
    let colon = name.iter().position(|byte| *byte == b':');
    &name[colon.map_or(0, |index| index + 1)..]
}
