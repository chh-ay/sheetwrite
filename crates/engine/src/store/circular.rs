//! Circular references: iterative calculation, and the loops a workbook
//! shows while iteration is off.

use super::tables::WithoutTable;
use super::transfer::sheet_handle;
use super::CellStore;
use crate::eval::IterationLimits;
use crate::formula_slots::{FormulaBits, FormulaId};
use crate::transfer::{Reader, TransferResult, Writer};
use crate::types::AbsCellKey;
use sheetwrite_document::{
    CalculationSettings, DocumentChanges, IterationCount, LargestChange, MadeBy, WorkbookChange,
};

#[derive(Default)]
pub(crate) struct Circular {
    /// `None` while iteration is off, as in a new Excel workbook, so circular
    /// references show 0. Boxed so workbooks that never turn iteration on pay
    /// one pointer.
    limits: Option<Box<IterationLimits>>,
    /// The formulas that show a circular reference while iteration is off:
    /// the members of each loop and every formula that reads one. A pass
    /// that does not recalculate one still reads it as circular, so a
    /// formula entered later that reads a loop shows 0 too, as in Excel.
    formulas: FormulaBits,
    /// The loops that close through the cells of a spill, with all their
    /// formulas. No written reference tells them, so they run again in each
    /// pass, which finds the loop again or not.
    spill_loops: Vec<Vec<FormulaId>>,
    /// Counts the changes of the loops, so the host reads the loops again
    /// only after one.
    revision: u32,
    keeps_values: bool,
}

impl Circular {
    pub(crate) const fn is_iterating(&self) -> bool {
        self.limits.is_some()
    }

    pub(crate) fn limits(&self) -> Option<IterationLimits> {
        self.limits.as_deref().copied()
    }

    /// Returns whether the limits changed.
    fn set_limits(&mut self, limits: Option<IterationLimits>) -> bool {
        if self.limits() == limits {
            return false;
        }

        self.limits = limits.map(Box::new);
        true
    }

    pub(crate) const fn formulas(&self) -> &FormulaBits {
        &self.formulas
    }

    pub(crate) fn insert(&mut self, id: FormulaId) {
        if self.formulas.insert(id) {
            self.count_change();
        }
    }

    pub(crate) fn remove(&mut self, id: FormulaId) {
        if self.formulas.remove(id) {
            self.count_change();
        }
    }

    /// Removes `ids`, which are all in the set, as one change.
    pub(crate) fn remove_all(&mut self, ids: &[FormulaId]) {
        if ids.is_empty() {
            return;
        }

        for &id in ids {
            self.formulas.remove(id);
        }
        self.count_change();
    }

    pub(crate) fn clear(&mut self) {
        self.take_spill_loops();
        if self.formulas.is_empty() {
            return;
        }

        self.formulas = FormulaBits::default();
        self.count_change();
    }

    /// Its formulas are named by their cells: one that was put back has a new id.
    #[cfg(test)]
    pub(crate) fn described(
        &self,
        place: impl Fn(FormulaId) -> Option<AbsCellKey> + Copy,
    ) -> String {
        let Self {
            limits,
            formulas,
            spill_loops,
            revision,
            keeps_values,
        } = self;
        let mut places: Vec<_> = formulas.ids().filter_map(place).collect();
        places.sort_unstable_by_key(|at| (at.sheet, at.row, at.column));
        let loops: Vec<Vec<_>> = spill_loops
            .iter()
            .map(|ids| ids.iter().map(|&id| place(id)).collect())
            .collect();
        let own_limits = limits
            .as_deref()
            .map(|own| (own.max_iterations(), own.max_change()));
        format!("circular {own_limits:?} {places:?} {loops:?} {revision} {keeps_values}")
    }

    pub(crate) const fn revision(&self) -> u32 {
        self.revision
    }

    /// Back to what the host has seen with this revision.
    pub(crate) fn restore(
        &mut self,
        ids: impl Iterator<Item = FormulaId>,
        spill_loops: Vec<Vec<FormulaId>>,
        revision: u32,
    ) {
        self.formulas = FormulaBits::default();
        for id in ids {
            self.formulas.insert(id);
        }
        self.spill_loops = spill_loops;
        self.revision = revision;
    }

    pub(crate) fn spill_loops(&self) -> &[Vec<FormulaId>] {
        &self.spill_loops
    }

    /// Adds a loop, unless it is part of a listed one.
    pub(crate) fn add_spill_loop(&mut self, formulas: Vec<FormulaId>) {
        let is_in = |listed: &Vec<FormulaId>| formulas.iter().all(|id| listed.contains(id));
        if self.spill_loops.iter().any(is_in) {
            return;
        }

        self.spill_loops.push(formulas);
        self.count_change();
    }

    pub(crate) fn take_spill_loops(&mut self) -> Vec<Vec<FormulaId>> {
        if !self.spill_loops.is_empty() {
            self.count_change();
        }
        std::mem::take(&mut self.spill_loops)
    }

    /// Whether the running pass keeps the value each circular formula holds
    /// instead of showing 0: a load, which keeps the values the file saved,
    /// and a recalculation that no edit started, as in Excel.
    pub(crate) const fn keeps_values(&self) -> bool {
        self.keeps_values
    }

    /// Returns what it was before.
    pub(crate) const fn set_keeps_values(&mut self, keeps_values: bool) -> bool {
        std::mem::replace(&mut self.keeps_values, keeps_values)
    }

    /// `formula_at` finds the id that a cell's formula has in the new store.
    pub(super) fn read_transfer(
        input: &mut Reader<'_>,
        sheets: usize,
        formula_at: impl Fn(AbsCellKey) -> Option<FormulaId>,
    ) -> TransferResult<Self> {
        let mut circular = Self::default();
        if input.bool()? {
            let max_iterations = input.u32()?;
            let max_change = f64::from_bits(input.u64()?);
            let limits = IterationLimits::new(max_iterations, max_change)
                .ok_or("invalid transferred iteration limits")?;
            circular.limits = Some(Box::new(limits));
        }

        let read_formula = |input: &mut Reader<'_>| {
            let cell = AbsCellKey {
                sheet: sheet_handle(input, sheets)?,
                row: input.u32()?,
                column: input.u32()?,
            };
            let formula = formula_at(cell).ok_or("invalid transferred circular reference")?;
            TransferResult::Ok(formula)
        };
        for _ in 0..input.count()? {
            circular.formulas.insert(read_formula(input)?);
        }
        for _ in 0..input.count()? {
            let formulas = (0..input.count()?).map(|_| read_formula(input));
            circular
                .spill_loops
                .push(formulas.collect::<Result<_, _>>()?);
        }
        circular.revision = input.u32()?;

        Ok(circular)
    }

    pub(super) fn write_transfer(
        &self,
        out: &mut Writer,
        location: impl Fn(FormulaId) -> Option<AbsCellKey>,
    ) {
        out.bool(self.is_iterating());
        if let Some(limits) = &self.limits {
            out.u32(limits.max_iterations());
            out.u64(limits.max_change().to_bits());
        }

        let write_cells = |out: &mut Writer, ids: &mut dyn Iterator<Item = FormulaId>| {
            let cells: Vec<_> = ids.filter_map(&location).collect();
            out.usize(cells.len());
            for cell in cells {
                out.u32(cell.sheet.raw());
                out.u32(cell.row);
                out.u32(cell.column);
            }
        };
        write_cells(out, &mut self.formulas.ids());
        out.usize(self.spill_loops.len());
        for formulas in &self.spill_loops {
            write_cells(out, &mut formulas.iter().copied());
        }
        out.u32(self.revision);
    }

    const fn count_change(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
}

impl CellStore {
    pub fn set_iterative_calculation(
        &mut self,
        enabled: bool,
        max_iterations: u32,
        max_change: f64,
    ) -> bool {
        let (Some(iterations_max), Some(change_max)) = (
            IterationCount::new(max_iterations),
            LargestChange::new(max_change),
        ) else {
            return false;
        };
        let settings = CalculationSettings {
            iterates: enabled,
            iterations_max,
            change_max,
        };
        let changes = DocumentChanges {
            workbook: vec![WorkbookChange::Calculation(settings)],
            ..DocumentChanges::default()
        };

        let changed = self.change_document(changes, MadeBy::Peer, WithoutTable::Nothing);
        if changed.is_ok_and(|undo| !undo.changes.workbook.is_empty()) {
            self.keeping_circular_values(Self::recompute_all_sheets);
        }
        true
    }

    /// The document has them. The next calculation runs with them.
    pub(super) fn read_calculation_settings(&mut self) {
        let settings = self.document().workbook_settings().calculation;
        let limits = IterationLimits::new(settings.iterations_max.get(), settings.change_max.get());
        if !self
            .circular
            .set_limits(limits.filter(|_| settings.iterates))
        {
            return;
        }

        // Which formulas sit on a circular reference is known only to a
        // pass, so every formula recalculates, as in Excel.
        for sheet in &mut self.sheets {
            sheet.formulas.mark_all_dirty();
        }
    }

    pub fn circular_references(&mut self) -> Vec<u32> {
        self.circular_loops()
    }

    pub const fn circular_revision(&self) -> u32 {
        self.circular.revision
    }
}
