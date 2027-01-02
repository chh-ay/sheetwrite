use crate::record::{checked_text, one_of, record, whole_number};
use crate::short_text::ShortText;

record! {
    /// What people can't do on a sheet, besides changing locked cells. It guards
    /// against mistakes: whoever has the file can take it off.
    #[derive(Default)]
    SheetProtection {
        password: Option<PasswordCheck> = "password",
        allows_formatting_cells: bool = "allowsFormattingCells",
        allows_formatting_rows: bool = "allowsFormattingRows",
        allows_formatting_columns: bool = "allowsFormattingColumns",
        allows_inserting_rows: bool = "allowsInsertingRows",
        allows_inserting_columns: bool = "allowsInsertingColumns",
        allows_inserting_links: bool = "allowsInsertingLinks",
        allows_deleting_rows: bool = "allowsDeletingRows",
        allows_deleting_columns: bool = "allowsDeletingColumns",
        allows_sorting: bool = "allowsSorting",
        allows_filtering: bool = "allowsFiltering",
        allows_pivots: bool = "allowsPivots",
        allows_editing_objects: bool = "allowsEditingObjects",
        allows_editing_scenarios: bool = "allowsEditingScenarios",
        refuses_selecting_locked_cells: bool = "refusesSelectingLockedCells",
        refuses_selecting_unlocked_cells: bool = "refusesSelectingUnlockedCells",
    }
}

/// What somebody wants to do on a sheet, besides changing the content of its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetAction {
    FormatCells,
    FormatRows,
    FormatColumns,
    InsertRows,
    InsertColumns,
    DeleteRows,
    DeleteColumns,
    /// Whole rows or columns to another place.
    MoveLines,
    /// Inserting or deleting cells so that others move aside.
    PushCells,
    /// Making or removing a group of rows or columns, not collapsing one.
    GroupLines,
    Sort,
    Filter,
    MergeCells,
    SetValidationRules,
    /// Making, renaming, resizing or removing one, its totals row and its filter buttons.
    ChangeTables,
    InsertLinks,
    /// Notes, charts, pictures and the like.
    EditObjects,
    ChangePivots,
}

impl SheetProtection {
    /// The one place that says what a protected sheet allows.
    #[must_use]
    pub const fn allows(&self, action: SheetAction) -> bool {
        match action {
            SheetAction::FormatCells => self.allows_formatting_cells,
            SheetAction::FormatRows => self.allows_formatting_rows,
            SheetAction::FormatColumns => self.allows_formatting_columns,
            SheetAction::InsertRows => self.allows_inserting_rows,
            SheetAction::InsertColumns => self.allows_inserting_columns,
            SheetAction::DeleteRows => self.allows_deleting_rows,
            SheetAction::DeleteColumns => self.allows_deleting_columns,
            // Never in Excel, whatever is allowed.
            SheetAction::MoveLines
            | SheetAction::PushCells
            | SheetAction::GroupLines
            | SheetAction::MergeCells
            | SheetAction::SetValidationRules
            | SheetAction::ChangeTables => false,
            SheetAction::Sort => self.allows_sorting,
            SheetAction::Filter => self.allows_filtering,
            SheetAction::InsertLinks => self.allows_inserting_links,
            SheetAction::EditObjects => self.allows_editing_objects,
            SheetAction::ChangePivots => self.allows_pivots,
        }
    }
}

record! {
    #[derive(Default)]
    WorkbookProtection {
        password: Option<PasswordCheck> = "password",
        /// Sheets can't be added, removed, renamed, moved, hidden or shown.
        locks_sheets: bool = "locksSheets",
        locks_windows: bool = "locksWindows",
    }
}

one_of! {
    /// Tells whether a password is the right one, without holding it.
    PasswordCheck {
        Hash(PasswordHash) = "hash",
        /// Of files from before Excel 2013. Many passwords have the same one.
        LegacyHash(LegacyHash) = "legacyHash",
        /// Of an entry that can't be read. No password opens it.
        Damaged(DamagedPassword) = "damaged",
    }
}

record! {
    /// The words of the file, so that saving keeps them.
    #[derive(Default)]
    DamagedPassword {
        algorithm: Option<ShortText> = "algorithm",
        salt: Option<ShortText> = "salt",
        hash: Option<ShortText> = "hash",
        round_count: Option<ShortText> = "roundCount",
        legacy_hash: Option<ShortText> = "legacyHash",
    }
}

record! {
    PasswordHash {
        /// As the file names it, such as `SHA-512`.
        algorithm: AlgorithmName = "algorithm",
        salt: Base64Text = "salt",
        hash: Base64Text = "hash",
        round_count: RoundCount = "roundCount",
    }
}

whole_number! {
    LegacyHash(u16), 0..=65_535
}

whole_number! {
    /// Excel does 100,000 and refuses to read more than this.
    RoundCount(u32), 0..=10_000_000
}

checked_text! {
    AlgorithmName: is_algorithm_name
}

fn is_algorithm_name(text: &str) -> bool {
    (1..=32).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
}

checked_text! {
    Base64Text: is_base64
}

impl Base64Text {
    pub(crate) fn bytes(&self) -> Vec<u8> {
        let digits = self.as_str().trim_end_matches('=').as_bytes();
        let mut bytes = Vec::with_capacity(digits.len() * 3 / 4);

        for group in digits.chunks(4) {
            let mut bits = 0;
            for place in 0..4 {
                bits = bits << 6 | group.get(place).map_or(0, |digit| base64_value(*digit));
            }

            // Four digits are three bytes; each missing digit is one byte less.
            bytes.extend_from_slice(&bits.to_be_bytes()[1..group.len()]);
        }

        bytes
    }
}

fn base64_value(digit: u8) -> u32 {
    let value = match digit {
        b'A'..=b'Z' => digit - b'A',
        b'a'..=b'z' => digit - b'a' + 26,
        b'0'..=b'9' => digit - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };

    u32::from(value)
}

fn is_base64(text: &str) -> bool {
    let digits = text.trim_end_matches('=');
    text.len() <= 256
        && text.len().is_multiple_of(4)
        && text.len() - digits.len() <= 2
        && digits
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
}
