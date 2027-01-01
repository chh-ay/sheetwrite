use sheetwrite_document::{
    AlgorithmName, Base64Text, DamagedPassword, FileProblems, LegacyHash, Loss, PasswordCheck,
    PasswordCheckFault, PasswordHash, ProblemCode, RoundCount, SheetProtection, ShortText,
};

use crate::number::{is_flag_off, parse_index};
use crate::spreadsheet::has_flag;
use crate::xml::tag::StartTag;

const DAMAGED_PASSWORD: Loss<'static> = (
    ProblemCode::DamagedPassword,
    "The password of the protection is damaged, so the sheet stays locked.",
);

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
                problems.report(DAMAGED_PASSWORD, None);
            }
            kept
        }))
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
            round_count: RoundCount::new(parse_index(
                tag.attribute(self.rounds.as_bytes())?.bytes(),
            )?)?,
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

/// A damaged file can have more than one.
pub(crate) fn add_sheet_protection(
    held: &mut Option<SheetProtection>,
    tag: StartTag<'_>,
    problems: &mut FileProblems,
) {
    *held = match (held.take(), read_sheet_protection(tag, problems)) {
        (Some(first), Some(second)) => Some(stricter_protection(first, second)),
        (first, second) => first.or(second),
    };
}

/// `None` if the element stands there without protecting anything.
fn read_sheet_protection(
    tag: StartTag<'_>,
    problems: &mut FileProblems,
) -> Option<SheetProtection> {
    let is_protected = tag.attribute(b"sheet");
    if is_protected.is_none_or(|flag| is_flag_off(flag.bytes())) {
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

#[cfg(test)]
mod tests;
