use sheetwrite_document::{
    AlgorithmName, Base64Text, FileProblems, LegacyHash, PasswordCheck, PasswordHash, RoundCount,
    SheetProtection, WorkbookProtection,
};

use super::FoundSettings;
use crate::number::{parse_flag, parse_index};
use crate::spreadsheet::has_flag;
use crate::xml::tag::StartTag;

use super::UNKNOWN_SETTING;

/// What a protected sheet can allow. A file says for each whether it is refused.
struct Permission {
    word: &'static str,
    is_refused_unless_said: bool,
    allowed: fn(&mut SheetProtection) -> &mut bool,
}

const fn refused(word: &'static str, allowed: fn(&mut SheetProtection) -> &mut bool) -> Permission {
    Permission {
        word,
        is_refused_unless_said: true,
        allowed,
    }
}

const fn allowed(word: &'static str, allowed: fn(&mut SheetProtection) -> &mut bool) -> Permission {
    Permission {
        word,
        is_refused_unless_said: false,
        allowed,
    }
}

const PERMISSIONS: [Permission; 13] = [
    refused("formatCells", |own| &mut own.allows_formatting_cells),
    refused("formatColumns", |own| &mut own.allows_formatting_columns),
    refused("formatRows", |own| &mut own.allows_formatting_rows),
    refused("insertColumns", |own| &mut own.allows_inserting_columns),
    refused("insertRows", |own| &mut own.allows_inserting_rows),
    refused("insertHyperlinks", |own| &mut own.allows_inserting_links),
    refused("deleteColumns", |own| &mut own.allows_deleting_columns),
    refused("deleteRows", |own| &mut own.allows_deleting_rows),
    refused("sort", |own| &mut own.allows_sorting),
    refused("autoFilter", |own| &mut own.allows_filtering),
    refused("pivotTables", |own| &mut own.allows_pivots),
    allowed("objects", |own| &mut own.allows_editing_objects),
    allowed("scenarios", |own| &mut own.allows_editing_scenarios),
];

/// The attributes for a password, which differ between sheets and workbooks.
struct PasswordWords {
    legacy: &'static [u8],
    algorithm: &'static [u8],
    hash: &'static [u8],
    salt: &'static [u8],
    rounds: &'static [u8],
}

const OF_SHEET: PasswordWords = PasswordWords {
    legacy: b"password",
    algorithm: b"algorithmName",
    hash: b"hashValue",
    salt: b"saltValue",
    rounds: b"spinCount",
};

const OF_WORKBOOK: PasswordWords = PasswordWords {
    legacy: b"workbookPassword",
    algorithm: b"workbookAlgorithmName",
    hash: b"workbookHashValue",
    salt: b"workbookSaltValue",
    rounds: b"workbookSpinCount",
};

impl PasswordWords {
    /// Without one, everybody can take the protection off. One that can't be read must not look
    /// like none.
    fn read(&self, tag: StartTag<'_>, problems: &mut FileProblems) -> Option<PasswordCheck> {
        let is_written = [self.hash, self.legacy]
            .iter()
            .any(|word| tag.attribute(word).is_some());
        let password = self
            .hash_of(tag)
            .map(PasswordCheck::Hash)
            .or_else(|| self.legacy_hash_of(tag).map(PasswordCheck::LegacyHash));
        if is_written && password.is_none() {
            problems.report(UNKNOWN_SETTING, None);
        }

        password
    }

    fn hash_of(&self, tag: StartTag<'_>) -> Option<PasswordHash> {
        let text = |name| Some(tag.attribute(name)?.decode());
        Some(PasswordHash {
            algorithm: AlgorithmName::new(&text(self.algorithm)?)?,
            salt: Base64Text::new(&text(self.salt)?)?,
            hash: Base64Text::new(&text(self.hash)?)?,
            round_count: RoundCount::new(parse_index(tag.attribute(self.rounds)?.bytes())?)?,
        })
    }

    fn legacy_hash_of(&self, tag: StartTag<'_>) -> Option<LegacyHash> {
        let digits = tag.attribute(self.legacy)?.decode();
        LegacyHash::new(u16::from_str_radix(&digits, 16).ok()?)
    }
}

/// The element can stand there without locking anything.
pub(crate) fn read_workbook_protection(
    tag: StartTag<'_>,
    problems: &mut FileProblems,
) -> Option<WorkbookProtection> {
    let locks_sheets = has_flag(tag, b"lockStructure");
    let locks_windows = has_flag(tag, b"lockWindows");
    (locks_sheets || locks_windows).then(|| WorkbookProtection {
        password: OF_WORKBOOK.read(tag, problems),
        locks_sheets,
        locks_windows,
    })
}

impl FoundSettings {
    /// The element can stand there without protecting anything.
    pub(super) fn read_protection(&mut self, tag: StartTag<'_>, problems: &mut FileProblems) {
        if !has_flag(tag, b"sheet") {
            return;
        }

        let mut protection = SheetProtection {
            password: OF_SHEET.read(tag, problems),
            refuses_selecting_locked_cells: has_flag(tag, b"selectLockedCells"),
            refuses_selecting_unlocked_cells: has_flag(tag, b"selectUnlockedCells"),
            ..SheetProtection::default()
        };
        for permission in &PERMISSIONS {
            let written = tag.attribute(permission.word.as_bytes());
            let is_refused = written.map_or(permission.is_refused_unless_said, |flag| {
                parse_flag(flag.bytes())
            });
            *(permission.allowed)(&mut protection) = !is_refused;
        }

        self.settings.protection = Some(protection);
    }
}
