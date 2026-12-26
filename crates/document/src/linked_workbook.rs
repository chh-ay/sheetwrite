//! Another workbook that formulas read, such as `[Budget.xlsx]Annual!A1`. The
//! values it had last are cells of the engine's sheets with the ids given here.

use sheetwrite_base::sheet_name_key;

use crate::column_id::is_a_name;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::moved_cells::{AfterMove, FollowsCells, MovedCells, WithoutMissingSheets};
use crate::object::DocumentObject;
use crate::on_demand_object::OnDemandObject;
use crate::record::{checked_list, checked_text, record};
use crate::repeats::first_repeat;
use crate::tabs::Tabs;
use crate::text_rules::is_within;

/// As many as the reader of XLSX files takes.
const SHEET_COUNT_MAX: usize = 65_536;
const NAME_COUNT_MAX: usize = 65_536;
const ADDRESS_UNITS_MAX: usize = 32_767;
const FORMULA_UNITS_MAX: usize = 8_192;

checked_text! {
    /// Of a workbook as formulas show it (`Budget 2024.xlsx`), of a sheet or of a
    /// defined name. Other programs allow names that Excel doesn't.
    NameInLink: is_a_name
}

checked_text! {
    /// As the file spells it: `Budget%202024.xlsx`, a path or a web address.
    LinkedWorkbookAddress: |address: &str| {
        !address.is_empty() && is_within(address, ADDRESS_UNITS_MAX)
    }
}

checked_text! {
    /// As the other workbook spells it, without `=`. Its references don't say
    /// which workbook they mean, so it isn't a `Formula` of this one.
    LinkedNameFormula: |formula: &str| {
        !formula.is_empty() && is_within(formula, FORMULA_UNITS_MAX)
    }
}

/// What formulas find the workbook by.
#[must_use]
pub fn book_key(name: &NameInLink) -> String {
    sheet_name_key(&format!("[{}]", name.as_str()))
}

record! {
    LinkedSheet {
        id: SheetId = "id",
        name: NameInLink = "name",
        /// Its cells are `#REF!` and not blank, because nothing is known of them.
        is_unread: bool = "unread",
    }
}

record! {
    LinkedName {
        name: NameInLink = "name",
        /// `None` for a name of the whole workbook.
        sheet_id: Option<SheetId> = "sheetId",
        formula: LinkedNameFormula = "formula",
    }
}

checked_list! {
    LinkedSheets of LinkedSheet, up to SHEET_COUNT_MAX, if |sheets: &[LinkedSheet]| {
        let keys: Vec<String> = sheets
            .iter()
            .map(|sheet| sheet_name_key(sheet.name.as_str()))
            .collect();

        first_repeat(keys.len(), &|one, other| keys[one].cmp(&keys[other])).is_none()
    }
}

checked_list! {
    LinkedNames of LinkedName, up to NAME_COUNT_MAX
}

record! {
    LinkedWorkbook changed by field {
        id: ObjectId = "id",
        name: NameInLink = "name",
        address: LinkedWorkbookAddress = "address",
        names: LinkedNames = "names",
        sheets: LinkedSheets = "sheets",
    }
}

impl LinkedWorkbook {
    #[must_use]
    pub fn of(object: &DocumentObject) -> Option<&Self> {
        if let Some(OnDemandObject::LinkedWorkbook(workbook)) = object.on_demand() {
            Some(workbook)
        } else {
            None
        }
    }
}

impl FollowsCells for LinkedWorkbook {
    const PLACE_FIELDS: &'static [&'static str] = &[];

    fn after_move(&self, _scope: &ObjectScope, _moved: &MovedCells<'_>) -> AfterMove<Self> {
        AfterMove::Same
    }

    /// Its sheets are no tabs, so none of them is missing.
    fn without_missing_sheets(&self, _tabs: &Tabs) -> WithoutMissingSheets<Self> {
        WithoutMissingSheets::Same
    }
}
