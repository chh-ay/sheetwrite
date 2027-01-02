use sheetwrite_document::{
    AlgorithmName, Base64Text, DamagedPassword, FileProblems, LegacyHash, Loss, PasswordCheck,
    PasswordCheckFault, PasswordHash, ProblemCode, RoundCount, SheetProtection, ShortText,
    WorkbookProtection,
};

use super::write::if_on;
use super::FoundSettings;
use crate::number::{is_flag_off, parse_index};
use crate::spreadsheet::has_flag;
use crate::xml::tag::StartTag;
use crate::xml::writer::{Element, OpenTag};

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
    damaged: Loss<'static>,
}

const OF_SHEET: PasswordWords = PasswordWords {
    legacy: "password",
    algorithm: "algorithmName",
    hash: "hashValue",
    salt: "saltValue",
    rounds: "spinCount",
    damaged: (
        ProblemCode::DamagedPassword,
        "The password of the protection is damaged, so the sheet stays locked.",
    ),
};

const OF_WORKBOOK: PasswordWords = PasswordWords {
    legacy: "workbookPassword",
    algorithm: "workbookAlgorithmName",
    hash: "workbookHashValue",
    salt: "workbookSaltValue",
    rounds: "workbookSpinCount",
    damaged: (
        ProblemCode::DamagedPassword,
        "The password of the workbook is damaged, so its sheets stay as they are.",
    ),
};

impl PasswordWords {
    /// `None` only if the file names no password: then everybody can take the protection off.
    fn read(&self, tag: StartTag<'_>, problems: &mut FileProblems) -> Option<PasswordCheck> {
        let is_written = |word: &str| tag.attribute(word.as_bytes()).is_some();
        let hash_words = [self.algorithm, self.hash, self.salt, self.rounds];
        let password = if hash_words.into_iter().any(is_written) {
            self.hash_of(tag).map(PasswordCheck::Hash)
        } else if is_written(self.legacy) {
            self.legacy_hash_of(tag).map(PasswordCheck::LegacyHash)
        } else {
            return None;
        };

        Some(password.unwrap_or_else(|| {
            let kept = PasswordCheck::Damaged(self.as_written(tag));
            if kept.attempt("").err() == Some(PasswordCheckFault::Damaged) {
                problems.report(self.damaged, None);
            }
            kept
        }))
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
            Some(PasswordCheck::Damaged(own)) => self.write_damaged(tag, own),
        }
    }

    /// As it was. Without any attribute, everybody could take the protection off, so a password of
    /// which nothing was kept gets an empty one, which is damaged, too.
    fn write_damaged<'x>(&self, tag: OpenTag<'x>, password: &DamagedPassword) -> OpenTag<'x> {
        let DamagedPassword {
            algorithm,
            salt,
            hash,
            round_count,
            legacy_hash,
        } = password;
        let words = [
            self.algorithm,
            self.hash,
            self.salt,
            self.rounds,
            self.legacy,
        ];
        let kept = [algorithm, hash, salt, round_count, legacy_hash];
        if kept.iter().all(|text| text.is_none()) {
            return tag.attribute(self.legacy, "");
        }

        let written = words.into_iter().zip(kept);
        written.fold(tag, |so_far, (word, text)| {
            so_far.optional_attribute(word, text.as_ref().map(ShortText::as_str))
        })
    }

    fn hash_of(&self, tag: StartTag<'_>) -> Option<PasswordHash> {
        let text = |name: &str| {
            let written = tag.attribute(name.as_bytes())?.decode();
            (!written.is_empty()).then_some(written)
        };
        Some(PasswordHash {
            algorithm: AlgorithmName::new(&text(self.algorithm)?)?,
            salt: Base64Text::new(&text(self.salt)?)?,
            hash: Base64Text::new(&text(self.hash)?)?,
            round_count: RoundCount::new(parse_index(text(self.rounds)?.as_bytes())?)?,
        })
    }

    fn legacy_hash_of(&self, tag: StartTag<'_>) -> Option<LegacyHash> {
        let digits = tag.attribute(self.legacy.as_bytes())?.decode();
        let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        let hash = is_hex.then(|| u16::from_str_radix(&digits, 16).ok())??;
        LegacyHash::new(hash)
    }

    fn as_written(&self, tag: StartTag<'_>) -> DamagedPassword {
        let text = |name: &str| ShortText::new(&tag.attribute(name.as_bytes())?.decode());
        DamagedPassword {
            algorithm: text(self.algorithm),
            salt: text(self.salt),
            hash: text(self.hash),
            round_count: text(self.rounds),
            legacy_hash: text(self.legacy),
        }
    }
}

/// Also on for a word that isn't a flag: a damaged file must not open what it closed.
fn closes(tag: StartTag<'_>, name: &str) -> bool {
    let flag = tag.attribute(name.as_bytes());
    flag.is_some_and(|written| !is_flag_off(written.bytes()))
}

/// A damaged file can have more than one. What one of them locks stays locked.
pub(crate) fn add_workbook_protection(
    held: &mut Option<WorkbookProtection>,
    tag: StartTag<'_>,
    problems: &mut FileProblems,
) {
    *held = match (held.take(), read_workbook_protection(tag, problems)) {
        (Some(first), Some(second)) => Some(WorkbookProtection {
            password: first.password.or(second.password),
            locks_sheets: first.locks_sheets || second.locks_sheets,
            locks_windows: first.locks_windows || second.locks_windows,
        }),
        (first, second) => first.or(second),
    };
}

/// The element can stand there without locking anything.
fn read_workbook_protection(
    tag: StartTag<'_>,
    problems: &mut FileProblems,
) -> Option<WorkbookProtection> {
    let locks_sheets = closes(tag, "lockStructure");
    let locks_windows = closes(tag, "lockWindows");
    (locks_sheets || locks_windows).then(|| WorkbookProtection {
        password: OF_WORKBOOK.read(tag, problems),
        locks_sheets,
        locks_windows,
    })
}

impl FoundSettings {
    /// A damaged file can have more than one.
    pub(super) fn add_protection(&mut self, tag: StartTag<'_>, problems: &mut FileProblems) {
        let held = &mut self.settings.protection;
        *held = match (held.take(), read_sheet_protection(tag, problems)) {
            (Some(first), Some(second)) => Some(stricter_protection(first, second)),
            (first, second) => first.or(second),
        };
    }
}

/// `None` if the element stands there without protecting anything.
fn read_sheet_protection(
    tag: StartTag<'_>,
    problems: &mut FileProblems,
) -> Option<SheetProtection> {
    if !closes(tag, "sheet") {
        return None;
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
            !is_flag_off(flag.bytes())
        });
        *(permission.allowed)(&mut protection) = !is_refused;
    }

    Some(protection)
}

/// What one of them refuses stays refused.
fn stricter_protection(mut first: SheetProtection, mut second: SheetProtection) -> SheetProtection {
    for Permission { allowed, .. } in &PERMISSIONS {
        *allowed(&mut first) &= *allowed(&mut second);
    }

    SheetProtection {
        password: first.password.take().or(second.password),
        refuses_selecting_locked_cells: first.refuses_selecting_locked_cells
            || second.refuses_selecting_locked_cells,
        refuses_selecting_unlocked_cells: first.refuses_selecting_unlocked_cells
            || second.refuses_selecting_unlocked_cells,
        ..first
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

#[cfg(test)]
mod tests;
