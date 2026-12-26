//! What a person can undo and redo.

use std::rc::Rc;

use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};
use sheetwrite_document::address::SheetArea;
use sheetwrite_document::document::SheetId;
use sheetwrite_document::edit::{
    ActionId, AfterRefusal, Direction, NewStep, NextTry, OthersCells, OthersLines, Outcome,
    Refusal, StepId, StepLimits, StepPart, TakenStep,
};
use wasm_bindgen::prelude::*;

use crate::formula_text::{areas_of, corners_of};

/// The steps that a person can undo and redo, in their order. JavaScript holds
/// the action of each part under a number.
///
/// Lists of parts are pairs of numbers: the action, and the bytes it holds.
#[wasm_bindgen]
#[derive(Debug)]
pub struct UndoSteps(sheetwrite_document::edit::UndoSteps);

const fn direction(is_undo: bool) -> Direction {
    if is_undo {
        Direction::Undo
    } else {
        Direction::Redo
    }
}

fn refusal(reason: &str, next_try: u8) -> Refusal {
    Refusal {
        reason: reason.to_owned(),
        next_try: match next_try {
            0 => NextTry::CanWork,
            1 => NextTry::MayWork,
            _ => NextTry::NeverWorks,
        },
    }
}

fn parts_from(pairs: &[u32]) -> Vec<StepPart> {
    let parts = pairs
        .as_chunks()
        .0
        .iter()
        .map(|&[action, bytes]| StepPart::Elsewhere {
            action: ActionId(action),
            byte_length: usize_from_u32(bytes),
        });
    parts.collect()
}

fn actions_of(parts: &[StepPart]) -> Vec<u32> {
    let actions = parts.iter().filter_map(|part| match part {
        StepPart::Elsewhere { action, .. } => Some(action.0),
        StepPart::Cells(_) => None,
    });
    actions.collect()
}

fn numbers_of(actions: Vec<ActionId>) -> Vec<u32> {
    actions.into_iter().map(|action| action.0).collect()
}

#[wasm_bindgen]
impl UndoSteps {
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new() -> Self {
        Self(sheetwrite_document::edit::UndoSteps::new(
            StepLimits::default(),
        ))
    }

    /// All steps, for a new copy of this module; `fromMemoryState` reads them there.
    #[wasm_bindgen(js_name = exportMemoryState)]
    #[must_use]
    pub fn export_memory_state(&self) -> Vec<u8> {
        self.0.to_bytes()
    }

    /// Throws when the bytes don't come from `exportMemoryState` of the same build.
    #[wasm_bindgen(js_name = fromMemoryState)]
    pub fn from_memory_state(bytes: &[u8]) -> Result<Self, JsError> {
        sheetwrite_document::edit::UndoSteps::from_bytes(bytes, StepLimits::default())
            .map(Self)
            .ok_or_else(|| JsError::new("invalid undo steps"))
    }

    /// Adds what the person just did. With `joins`, from `openStep` right after the
    /// edit before, one undo takes both back.
    #[wasm_bindgen(js_name = push)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a WebAssembly export: JavaScript passes the lists as they are, without building an object per call"
    )]
    pub fn push(
        &mut self,
        name: &str,
        undo: &[u32],
        redo: &[u32],
        moves_cells: bool,
        joins: Option<u32>,
    ) {
        let step = NewStep {
            name: Rc::from(name),
            undo: parts_from(undo),
            redo: parts_from(redo),
            moves_cells,
        };
        self.0.push(step, joins.map(StepId::from_number));
    }

    /// The step that the next edit can still join.
    #[wasm_bindgen(js_name = openStep)]
    #[must_use]
    pub fn open_step(&self) -> Option<u32> {
        self.0.open_step().map(StepId::number)
    }

    /// The next edit starts a step of its own.
    #[wasm_bindgen(js_name = closeStep)]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen can't export a const function"
    )]
    pub fn close_step(&mut self) {
        self.0.close_step();
    }

    /// The name of a step.
    #[wasm_bindgen(js_name = nameOf)]
    #[must_use]
    pub fn name_of(&self, step: u32) -> String {
        let name = self.0.name(StepId::from_number(step));
        name.unwrap_or_default().to_owned()
    }

    /// Takes the step that `next` gives, to undo or redo it. One of the `finish`
    /// functions must follow, except when it is given up. Adds up: 1 when it is
    /// given up, because someone else moved the same cells; 2 when someone else
    /// took something from it; 4 when someone else edited since, so
    /// `finishApplied` needs the way back.
    #[wasm_bindgen(js_name = take)]
    pub fn take(&mut self, is_undo: bool) -> Option<u32> {
        Some(match self.0.take(direction(is_undo))? {
            TakenStep::Parts {
                is_shortened,
                is_others_after,
                ..
            } => (u32::from(is_shortened) << 1) | (u32::from(is_others_after) << 2),
            TakenStep::GivenUp => 1,
        })
    }

    /// What `finishRefused` will do: 0 when the step stays, 1 when it is given up,
    /// and 2 when the steps before it are given up with it.
    #[wasm_bindgen(js_name = afterRefusal)]
    #[must_use]
    pub fn after_refusal(&self, reason: &str, next_try: u8) -> u8 {
        match self.0.after_refusal(&refusal(reason, next_try)) {
            AfterRefusal::Kept => 0,
            AfterRefusal::GivenUp {
                with_steps_before: false,
            } => 1,
            AfterRefusal::GivenUp {
                with_steps_before: true,
            } => 2,
        }
    }

    /// The step applied. `done` holds the parts that did, when some of it was left
    /// out for good, and `way_back` what leads back, when others wrote since.
    #[wasm_bindgen(js_name = finishApplied)]
    pub fn finish_applied(&mut self, done: Option<Vec<u32>>, way_back: Option<Vec<u32>>) {
        self.0.finish(Outcome::Applied {
            done: done.map(|pairs| parts_from(&pairs)),
            way_back: way_back.map(|pairs| parts_from(&pairs)),
        });
    }

    /// The step was refused, for `reason`. `next_try` is 0 when it can work later, 1
    /// when a second refusal for the same reason means that it never works, and 2
    /// when it never works.
    #[wasm_bindgen(js_name = finishRefused)]
    pub fn finish_refused(&mut self, reason: &str, next_try: u8) {
        self.0.finish(Outcome::Refused(refusal(reason, next_try)));
    }

    /// The step didn't apply, and nothing says why. It stays as it was.
    #[wasm_bindgen(js_name = finishFailed)]
    pub fn finish_failed(&mut self) {
        self.0.finish(Outcome::Failed);
    }

    /// Someone else moved what the step moved. It says so when its turn comes, and
    /// the ones behind it are gone.
    #[wasm_bindgen(js_name = giveUpFrom)]
    pub fn give_up_from(&mut self, step: u32) {
        self.0.give_up_from(StepId::from_number(step));
    }

    /// Forgets the step that was undone last, so that nothing can redo it.
    #[wasm_bindgen(js_name = forgetUndone)]
    pub fn forget_undone(&mut self, step: u32) {
        self.0.forget_undone(StepId::from_number(step));
    }

    #[wasm_bindgen(js_name = clear)]
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// The step that `take` gives next; `undefined` when there is none.
    #[wasm_bindgen(js_name = next)]
    pub fn next(&self, is_undo: bool) -> Option<u32> {
        self.0.next(direction(is_undo)).map(StepId::number)
    }

    /// The steps that can be undone, or redone, the newest first. For each: its
    /// number, 1 when it has cells from `othersWrote` or else 0, and twice a count
    /// with that many actions, first those that apply next.
    #[wasm_bindgen(js_name = fromNewest)]
    #[must_use]
    pub fn from_newest(&self, is_undo: bool) -> Vec<u32> {
        let mut numbers = Vec::new();
        for step in self.0.from_newest(direction(is_undo)) {
            numbers.extend([step.id.number(), u32::from(step.has_others_cells)]);

            for parts in [step.next, step.back] {
                let actions = actions_of(parts);
                numbers.push(u32_from_usize(actions.len()));
                numbers.extend(actions);
            }
        }
        numbers
    }

    /// Someone else's edit applied, whatever it was.
    #[wasm_bindgen(js_name = othersEdited)]
    pub fn others_edited(&mut self) {
        self.0.others_edited();
    }

    /// Someone else wrote in these cells of a sheet. Five numbers for each area: a
    /// step, then the first row and column and the last row and column, as they
    /// are where that step applies next.
    #[wasm_bindgen(js_name = othersWrote)]
    pub fn others_wrote(&mut self, sheet_id: &str, areas: &[u32]) {
        let Some(sheet) = SheetId::new(sheet_id) else {
            return;
        };

        for &[step, top, left, bottom, right] in areas.as_chunks().0 {
            let area = areas_of(&[top, left, bottom, right]).into_iter();
            let written = area.map(|cells| SheetArea {
                sheet_id: sheet.clone(),
                area: cells,
            });
            self.0.others_wrote(StepId::from_number(step), written);
        }
    }

    /// Moves the cells from `othersWrote` with rows or columns that someone else
    /// edited. `numbers` is what `formulaAfterEdit` takes as `edits`.
    #[wasm_bindgen(js_name = moveOthersCells)]
    pub fn move_others_cells(&mut self, step: u32, sheet_id: &str, numbers: &[u32]) {
        let line_edits = sheetwrite_engine::line_edits(numbers);
        if let (Some(sheet), Some(edits)) = (SheetId::new(sheet_id), line_edits) {
            let lines = OthersLines {
                sheet,
                // No formula reads these cells.
                sheet_name: Rc::from(""),
                edits,
            };
            self.0.move_others_cells(StepId::from_number(step), &lines);
        }
    }

    /// The sheets with cells from `othersWrote`.
    #[wasm_bindgen(js_name = othersSheets)]
    #[must_use]
    pub fn others_sheets(&self, step: u32) -> Vec<String> {
        let cells = self.0.others_cells(StepId::from_number(step));
        let sheets = cells.map(OthersCells::sheets).into_iter().flatten();
        sheets.map(|sheet| sheet.as_str().to_owned()).collect()
    }

    /// The cells from `othersWrote` on a sheet: four numbers for each area, from the
    /// top.
    #[wasm_bindgen(js_name = othersCells)]
    #[must_use]
    pub fn others_cells(&self, step: u32, sheet_id: &str) -> Vec<u32> {
        let cells = self.0.others_cells(StepId::from_number(step));
        let sheet = SheetId::new(sheet_id);
        let areas = cells
            .zip(sheet.as_ref())
            .map(|(all, own)| all.on_sheet(own));
        corners_of(areas.into_iter().flatten())
    }

    /// Removes the actions that someone else's edit left empty. A step that can't
    /// be undone and redone any more stays, and does nothing.
    #[wasm_bindgen(js_name = removeEmptied)]
    pub fn remove_emptied(&mut self, step: u32, emptied: &[u32]) {
        let actions: Vec<_> = emptied.iter().copied().map(ActionId).collect();
        self.0.remove_emptied(StepId::from_number(step), &actions);
    }

    /// Someone else took something from the step, which `take` then says.
    #[wasm_bindgen(js_name = markShortened)]
    pub fn mark_shortened(&mut self, step: u32) {
        self.0.mark_shortened(StepId::from_number(step));
    }

    /// The actions that no step needs any more. Each is given once.
    #[wasm_bindgen(js_name = takeDropped)]
    pub fn take_dropped(&mut self) -> Vec<u32> {
        numbers_of(self.0.take_dropped())
    }
}

impl Default for UndoSteps {
    fn default() -> Self {
        Self::new()
    }
}
