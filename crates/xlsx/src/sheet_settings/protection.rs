use sheetwrite_document::{
    AlgorithmName, Base64Text, FileProblems, LegacyHash, PasswordCheck, PasswordHash, RoundCount,
    SheetProtection, WorkbookProtection,
};

use super::write::if_on;
use super::FoundSettings;
use crate::number::{parse_flag, parse_index};
use crate::spreadsheet::has_flag;
use crate::xml::tag::StartTag;
use crate::xml::writer::{Element, OpenTag};

use crate::problem::UNKNOWN_SETTING;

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
    legacy: &'static str,
    algorithm: &'static str,
    hash: &'static str,
    salt: &'static str,
    rounds: &'static str,
}

const OF_SHEET: PasswordWords = PasswordWords {
    legacy: "password",
    algorithm: "algorithmName",
    hash: "hashValue",
    salt: "saltValue",
    rounds: "spinCount",
};

const OF_WORKBOOK: PasswordWords = PasswordWords {
    legacy: "workbookPassword",
    algorithm: "workbookAlgorithmName",
    hash: "workbookHashValue",
    salt: "workbookSaltValue",
    rounds: "workbookSpinCount",
};

impl PasswordWords {
    /// Without one, everybody can take the protection off. One that can't be read must not look
    /// like none.
    fn read(&self, tag: StartTag<'_>, problems: &mut FileProblems) -> Option<PasswordCheck> {
        let is_written = [self.hash, self.legacy]
            .iter()
            .any(|word| tag.attribute(word.as_bytes()).is_some());
        let password = self
            .hash_of(tag)
            .map(PasswordCheck::Hash)
            .or_else(|| self.legacy_hash_of(tag).map(PasswordCheck::LegacyHash));
        if is_written && password.is_none() {
            problems.report(UNKNOWN_SETTING, None);
        }

        password
    }

    fn write<'x>(&self, tag: OpenTag<'x>, password: Option<&PasswordCheck>) -> OpenTag<'x> {
        match password {
            None => tag,
            Some(PasswordCheck::LegacyHash(hash)) => {
                tag.attribute(self.legacy, format!("{:04X}", hash.get()).as_str())
            }
            Some(PasswordCheck::Hash(own)) => tag
                .attribute(self.algorithm, own.algorithm.as_str())
                .attribute(self.hash, own.hash.as_str())
                .attribute(self.salt, own.salt.as_str())
                .attribute(self.rounds, own.round_count.get()),
        }
    }

    fn hash_of(&self, tag: StartTag<'_>) -> Option<PasswordHash> {
        let text = |name: &str| Some(tag.attribute(name.as_bytes())?.decode());
        Some(PasswordHash {
            algorithm: AlgorithmName::new(&text(self.algorithm)?)?,
            salt: Base64Text::new(&text(self.salt)?)?,
            hash: Base64Text::new(&text(self.hash)?)?,
            round_count: RoundCount::new(parse_index(
                tag.attribute(self.rounds.as_bytes())?.bytes(),
            )?)?,
        })
    }

    fn legacy_hash_of(&self, tag: StartTag<'_>) -> Option<LegacyHash> {
        let digits = tag.attribute(self.legacy.as_bytes())?.decode();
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

pub(super) fn write_sheet_protection(sheet: &mut Element<'_>, protection: &SheetProtection) {
    let mut tag = OF_SHEET.write(sheet.child("sheetProtection"), protection.password.as_ref());
    tag = tag
        .attribute("sheet", true)
        .optional_attribute(
            "selectLockedCells",
            if_on(protection.refuses_selecting_locked_cells),
        )
        .optional_attribute(
            "selectUnlockedCells",
            if_on(protection.refuses_selecting_unlocked_cells),
        );

    let mut own = protection.clone();
    for permission in &PERMISSIONS {
        let is_refused = !*(permission.allowed)(&mut own);
        let differs = is_refused != permission.is_refused_unless_said;
        tag = tag.optional_attribute(permission.word, differs.then_some(is_refused));
    }
}

pub(crate) fn write_workbook_protection(
    workbook: &mut Element<'_>,
    protection: &WorkbookProtection,
) {
    let tag = workbook.child("workbookProtection");
    OF_WORKBOOK
        .write(tag, protection.password.as_ref())
        .optional_attribute("lockStructure", if_on(protection.locks_sheets))
        .optional_attribute("lockWindows", if_on(protection.locks_windows));
}
