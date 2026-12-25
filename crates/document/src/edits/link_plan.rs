//! New values for a linked workbook, as Excel's Update Values reads them.

use sheetwrite_base::{sheet_name_key, CellPos};

use crate::cell_block::CellBlock;
use crate::change::Change;
use crate::edits::allowed_change::{AllowedChange, EditedObject};
use crate::edits::cell_input::CellInputs;
use crate::edits::edit::EditAction;
use crate::edits::object_plan::ObjectPlace;
use crate::edits::plan::{area_of_sheet, not_possible, Planner};
use crate::edits::target::Refusal;
use crate::ids::{ObjectId, SheetId};
use crate::linked_workbook::{LinkedSheet, LinkedSheets, LinkedWorkbook, NameInLink};
use crate::object::patch::ObjectPatch;
use crate::object::DocumentObject;
use crate::object_type::ObjectType;
use crate::on_demand_object::OnDemandObject;
use crate::problem::{Problem, ProblemCode};
use crate::record::{Fields, Input};
use crate::sheet_area::SheetArea;

/// All that is known of a sheet of the other workbook. Its other cells are blank.
#[derive(Clone, Debug)]
pub struct GivenLinkedSheet {
    name: NameInLink,
    blocks: Vec<(CellPos, CellBlock)>,
}

impl GivenLinkedSheet {
    pub(super) fn read(input: &mut Input<'_, '_>) -> Self {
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

impl Planner<'_> {
    /// A sheet that isn't among `given` is gone from the other workbook.
    pub(super) fn set_linked_values(
        &mut self,
        id: ObjectId,
        given: Vec<GivenLinkedSheet>,
    ) -> Result<(), Refusal> {
        let place = ObjectPlace::of_workbook();
        let before = self.object(&place, ObjectType::LinkedWorkbook, id)?;
        let Some(OnDemandObject::LinkedWorkbook(known)) = before.on_demand() else {
            return Err(not_possible(EditAction::SetLinkedValues));
        };

        let sheets = given.iter().map(|sheet| self.linked_sheet(known, sheet));
        let sheets = LinkedSheets::new(sheets.collect()).ok_or_else(|| {
            let message = "Two sheets of the linked workbook have the same name.";
            Box::new(Problem::new(ProblemCode::NameTaken, message))
        })?;
        let after = LinkedWorkbook {
            sheets,
            ..known.as_ref().clone()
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
        let patch = ObjectPatch::between(place.scope().clone(), &before, whole.into());
        if let Some(patch) = patch.filter(|changed| !changed.is_empty()) {
            self.keep_object(&place, EditedObject::Changed { before, patch });
        }
        self.list.changes.extend(allowed);
        Ok(())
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
