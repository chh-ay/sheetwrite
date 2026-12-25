//! Linked workbooks: Excel's Update Values and Break Link.

use sheetwrite_base::{sheet_name_key, CellPos};

use crate::cell_block::CellBlock;
use crate::change::Change;
use crate::edits::allowed_change::{AllowedChange, EditedObject};
use crate::edits::cell_input::CellInputs;
use crate::edits::edit::EditAction;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::{area_of_sheet, not_possible, Planner};
use crate::edits::target::{Refusal, Target};
use crate::edits::workbook::LinkReaders;
use crate::ids::{ObjectId, ObjectScope, SheetId};
use crate::linked_workbook::{book_key, LinkedSheet, LinkedSheets, LinkedWorkbook, NameInLink};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::problem::{Problem, ProblemCode};
use crate::record::{Fields, Input};
use crate::sheet_area::SheetArea;

/// In the message that a workbook is still used.
const READERS_SHOWN_MAX: usize = 5;

/// All that is known of a sheet of the other workbook. Its other cells are blank.
#[derive(Clone, Debug)]
pub struct GivenLinkedSheet {
    name: NameInLink,
    blocks: Vec<(CellPos, CellBlock)>,
}

impl GivenLinkedSheet {
    pub(super) fn read_all(input: &mut Input<'_, '_>) -> Vec<Self> {
        let mut sheets = Vec::new();
        input.each_entry(usize::MAX, |sheet| sheets.push(Self::read(sheet)));
        sheets
    }

    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &["name", "blocks"]);
        let mut blocks = Vec::new();
        fields.read("blocks", |list| {
            list.each_entry(usize::MAX, |entry| {
                let block = Fields::open(entry, &["firstCell", "values"]);
                let first = block.field("firstCell");
                let values = block.read("values", read_values);
                blocks.extend(values.map(|cells| (first, cells)));
            });
        });

        Self {
            name: fields.field("name"),
            blocks,
        }
    }
}

fn read_values(input: &mut Input<'_, '_>) -> Option<CellBlock> {
    match CellInputs::read(input) {
        CellInputs::Block(block) => {
            let is_calculated = block
                .content()
                .is_some_and(|content| content.formula_count() > 0);
            if is_calculated {
                input.explain(|| "has a formula, and a linked sheet only has values".to_owned());
            }
            Some(block)
        }
        CellInputs::One(_) | CellInputs::Nothing => {
            input.explain(|| "needs rows of cells, such as [[1, 2], [3, 4]]".to_owned());
            None
        }
    }
}

fn linked_workbook(object: &DocumentObject) -> Option<&LinkedWorkbook> {
    if let Some(OnDemandObject::LinkedWorkbook(workbook)) = object.on_demand() {
        Some(workbook)
    } else {
        None
    }
}

impl Planner<'_> {
    /// A sheet that isn't among `given` is gone from the other workbook.
    pub(super) fn set_linked_values(
        &mut self,
        id: ObjectId,
        given: Vec<GivenLinkedSheet>,
    ) -> Result<(), Refusal> {
        let place = ObjectPlace::of_workbook();
        let before = self.object(&place, ObjectType::LinkedWorkbook, id)?;
        let known =
            linked_workbook(&before).ok_or_else(|| not_possible(EditAction::SetLinkedValues))?;

        let given_sheets = given.iter().map(|sheet| self.linked_sheet(known, sheet));
        let sheets = LinkedSheets::new(given_sheets.collect()).ok_or_else(|| {
            let message = "Two sheets of the linked workbook have the same name.";
            Box::new(Problem::new(ProblemCode::NameTaken, message))
        })?;
        let after = LinkedWorkbook {
            sheets,
            ..known.clone()
        };

        let mut changes = Vec::new();
        for (sheet, new) in after.sheets.as_slice().iter().zip(given) {
            let size = self.workbook.size_of_linked_sheet(&sheet.id);
            changes.extend(size.and_then(area_of_sheet).map(|area| {
                Change::ClearCells(SheetArea {
                    sheet_id: sheet.id.clone(),
                    area,
                })
            }));
            changes.extend(new.blocks.into_iter().map(|(first, block)| Change::Cells {
                sheet: sheet.id.clone(),
                first,
                block: Box::new(block),
            }));
        }
        let allowed = AllowedChange::linked_values(&after, changes);

        let whole = DocumentObject::from(OnDemandObject::LinkedWorkbook(Box::new(after)));
        let between = ObjectPatch::between(place.scope().clone(), &before, whole.into());
        if let Some(patch) = between.filter(|changed| !changed.is_empty()) {
            self.keep_object(&place, EditedObject::Changed { before, patch });
        }
        self.list.changes.extend(allowed);
        Ok(())
    }

    /// As Excel does it: names stay, and with them the link. A formula that fills several cells
    /// becomes the values of all of them.
    pub(super) fn break_links(&mut self, ids: Vec<ObjectId>) -> Result<(), Refusal> {
        for id in ids {
            let place = ObjectPlace::of_workbook();
            let before = self.object(&place, ObjectType::LinkedWorkbook, id)?;
            let readers = self.readers_of(&before);

            let mut is_read = !readers.names.is_empty();
            for (sheet, area) in &readers.cells {
                is_read |= !self.keep_results(&Target { sheet, area: *area })?;
            }

            if !is_read {
                self.keep_object(&place, EditedObject::Removed(before));
            }
        }

        Ok(())
    }

    /// Returns `false` when a lock closes some of the cells, which is reported then.
    fn keep_results(&mut self, target: &Target<'_>) -> Result<bool, Refusal> {
        self.check_size(target)?;
        let open = self.ask_locks(target).open();
        if !open.iter().any(|cells| cells.area() == target.area) {
            return Ok(false);
        }

        for cells in self.writable(target, open)? {
            let shown = self.workbook.shown_values(cells.open().cells());
            let block = shown.ok_or_else(|| {
                let message = "A formula with a link has no result to keep yet.";
                let problem = Problem::new(ProblemCode::NotLoaded, message);
                Box::new(problem.at(target.reference(target.area)))
            })?;
            self.keep_write(target, cells, block)?;
        }

        Ok(true)
    }

    /// A link that gets the source of another one becomes one with it, as in Excel, and shows its
    /// values. Returns whether it did. Another file with the same name isn't the same source.
    pub(super) fn join_links(&mut self, before: &DocumentObject, after: &DocumentObject) -> bool {
        let (Some(earlier), Some(changed)) = (linked_workbook(before), linked_workbook(after))
        else {
            return false;
        };
        let is_renamed = book_key(&earlier.name) != book_key(&changed.name);
        let found = self
            .workbook
            .linked_workbook_called(&changed.name)
            .filter(|_| is_renamed);
        let Some(other) = found else {
            return false;
        };
        if changed.address != other.address && changed.address != earlier.address {
            return false;
        }

        let joined = LinkedWorkbook {
            id: earlier.id.clone(),
            ..other.clone()
        };
        let whole = DocumentObject::from(OnDemandObject::LinkedWorkbook(Box::new(joined)));
        let patch = ObjectPatch::between(ObjectScope::Workbook, before, whole.into());
        let change = patch.map(|content| AllowedChange::joined_links(content, &other));
        self.list.changes.extend(change);
        true
    }

    /// Without the workbook, whatever reads it would show `#REF!`.
    pub(super) fn check_not_read(&self, object: &DocumentObject) -> Result<(), Refusal> {
        let readers = self.readers_of(object);
        let cells = readers.cells.iter();
        let mut places: Vec<String> = cells
            .take(READERS_SHOWN_MAX)
            .map(|(sheet, area)| Target { sheet, area: *area }.reference(*area).to_string())
            .collect();
        let count = readers.cells.len() + readers.names.len();
        places.extend(readers.names);
        places.truncate(READERS_SHOWN_MAX);
        if places.is_empty() {
            return Ok(());
        }

        let more = count - places.len();
        let others = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        let message = format!(
            "The linked workbook is still used by {}{others}.",
            places.join(", ")
        );
        Err(Box::new(Problem::new(
            ProblemCode::LinkedWorkbookInUse,
            message,
        )))
    }

    /// Nothing for another object.
    fn readers_of(&self, object: &DocumentObject) -> LinkReaders {
        linked_workbook(object).map_or_else(LinkReaders::default, |workbook| {
            self.workbook
                .readers_of_linked_workbook(workbook.name.as_str())
        })
    }

    /// A sheet keeps its id, so that what reads it goes on reading it.
    fn linked_sheet(&self, known: &LinkedWorkbook, given: &GivenLinkedSheet) -> LinkedSheet {
        let key = sheet_name_key(given.name.as_str());
        let mut sheets = known.sheets.as_slice().iter();
        let earlier = sheets.find(|sheet| sheet_name_key(sheet.name.as_str()) == key);

        LinkedSheet {
            id: earlier.map_or_else(
                || SheetId::from(self.workbook.new_object_id()),
                |sheet| sheet.id.clone(),
            ),
            name: given.name.clone(),
            is_unread: false,
        }
    }
}
