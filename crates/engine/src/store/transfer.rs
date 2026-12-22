//! Same-build instance migration; never exposed as the document persistence format.

use super::*;
#[cfg(any(target_arch = "wasm32", test))]
use crate::calc::{is_external_sheet, NamedRangeRef, RefFlags, SheetRef};
use crate::transfer::Writer;
#[cfg(any(target_arch = "wasm32", test))]
use crate::transfer::{Reader, TransferInput, TransferResult};
#[cfg(any(target_arch = "wasm32", test))]
use crate::types::{CellRange, ReadSet};

const STORE_TAG: u32 = 0x32524d53;

fn write_names(out: &mut Writer, names: &FxHashMap<String, SheetHandle>) {
    out.usize(names.len());
    for (name, &handle) in names {
        out.text(name);
        out.usize(handle.index());
    }
}

/// Read a sheet handle and check that it names one of the `sheets`
/// transferred sheets, so a malformed transfer fails while it is read
/// instead of panicking after the store is published.
#[cfg(any(target_arch = "wasm32", test))]
// One shared check instead of a copy at every handle the decoder reads.
#[inline(never)]
fn sheet_handle(input: &mut Reader<'_>, sheets: usize) -> TransferResult<SheetHandle> {
    let handle = SheetHandle::from_raw(input.u32()?);
    if handle.index() >= sheets {
        return Err("invalid transferred sheet handle".into());
    }

    Ok(handle)
}

#[cfg(any(target_arch = "wasm32", test))]
fn read_names(
    input: &mut Reader<'_>,
    sheets: usize,
) -> TransferResult<FxHashMap<String, SheetHandle>> {
    (0..input.count()?)
        .map(|_| Ok((input.text()?, sheet_handle(input, sheets)?)))
        .collect()
}

pub(super) fn write_formula(
    out: &mut Writer,
    entry: &FormulaEntry,
    sheet: SheetHandle,
    names: &WrittenNames<'_>,
) {
    out.text(&entry.source(names));
    // A reference formula always has its target cell.
    let reference = entry.reference_target(sheet);
    out.bool(reference.is_some());

    if let Some(target) = reference {
        out.u32(target.sheet.raw());
        out.u32(target.row);
        out.u32(target.column);
    }

    out.bool(entry.ast.is_some());
    out.error(entry.source_error());
    out.bool(entry.volatile());
    out.bool(entry.has_spill_refs());
    out.bool(entry.produces_array());
    out.usize(entry.reads.cells.len());

    for key in &entry.reads.cells {
        out.u32(key.sheet.raw());
        out.u32(key.row);
        out.u32(key.column);
    }

    out.usize(entry.reads.ranges.len());

    for range in &entry.reads.ranges {
        out.u32(range.sheet.raw());
        out.u32(range.row_start);
        out.u32(range.col_start);
        out.u32(range.row_end);
        out.u32(range.col_end);
    }
}

#[cfg(any(target_arch = "wasm32", test))]
impl CellStore {
    pub(super) fn read_transfer_formula(
        &self,
        input: &mut Reader<'_>,
        sheet: SheetHandle,
        row: u32,
        column: u32,
    ) -> TransferResult<FormulaEntry> {
        let source = input.text()?;
        let sheets = self.sheet_names.len();

        let is_reference = input.bool()?;
        let reference_ast = if is_reference {
            let target = AbsCellKey {
                sheet: sheet_handle(input, sheets)?,
                row: input.u32()?,
                column: input.u32()?,
            };

            Some(Ast::AbsCell(
                SheetRef {
                    handle: target.sheet,
                },
                target.row,
                target.column,
                RefFlags::default(),
            ))
        } else {
            None
        };

        let (ast, features) = if input.bool()? {
            if is_reference {
                (reference_ast, ParseFeatures::default())
            } else {
                #[expect(clippy::map_err_ignore, reason = "the host needs only the failure")]
                let (tree, features) = self
                    .resolve_formula_ast(&source, sheet, row, column)
                    .map_err(|_| "invalid transferred formula".to_owned())?;
                (Some(tree), features)
            }
        } else {
            (None, ParseFeatures::default())
        };
        let source_error = input.error()?;
        let volatile = input.bool()?;
        let has_spill_refs = input.bool()?;
        let produces_array = input.bool()?;

        let cells = (0..input.count()?)
            .map(|_| {
                Ok(AbsCellKey {
                    sheet: sheet_handle(input, sheets)?,
                    row: input.u32()?,
                    column: input.u32()?,
                })
            })
            .collect::<TransferResult<Vec<_>>>()?;

        let ranges = (0..input.count()?)
            .map(|_| {
                Ok(CellRange {
                    sheet: sheet_handle(input, sheets)?,
                    row_start: input.u32()?,
                    col_start: input.u32()?,
                    row_end: input.u32()?,
                    col_end: input.u32()?,
                })
            })
            .collect::<TransferResult<Vec<_>>>()?;

        let mut entry = crate::eval::place::with_formula_origin((row, column), || {
            FormulaEntry::transferred_source(
                ast,
                source,
                ReadSet { cells, ranges },
                features,
                self.name_scope(sheet),
            )
        });
        entry.set_source_error(source_error);
        entry.set_reference(is_reference);
        entry.set_volatile(volatile);
        entry.set_has_spill_refs(has_spill_refs);
        entry.set_produces_array(produces_array);

        Ok(entry)
    }

    /// Reads the tab order, which lists each live sheet once; sheets of
    /// linked workbooks hold values but are not tabs. 3-D reference spans
    /// resolve in this order, while sheet handles stay independent of it.
    fn read_tab_order(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        let sheets = self.sheet_names.len();
        let mut placed = vec![false; sheets];
        let order = (0..input.count()?)
            .map(|_| {
                let handle = sheet_handle(input, sheets)?;
                if !self.sheet_alive[handle] || std::mem::replace(&mut placed[handle], true) {
                    return Err("invalid transferred tab order".to_owned());
                }
                Ok(handle)
            })
            .collect::<TransferResult<Vec<_>>>()?;
        let tabs = self
            .sheet_alive
            .iter()
            .zip(&self.sheet_names)
            .filter(|&(&alive, name)| alive && !is_external_sheet(name))
            .count();
        if order.len() != tabs {
            return Err("invalid transferred tab order".into());
        }
        if order != self.tab_order().as_ref() {
            self.sheet_order = Some(Box::new(order));
        }
        Ok(())
    }

    /// Reads the defined names: the named ranges, then the named formulas.
    fn read_defined_names(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        let sheets = self.sheet_names.len();
        for _ in 0..input.count()? {
            let scope = if input.bool()? {
                Some(sheet_handle(input, sheets)?)
            } else {
                None
            };

            let key = input.text()?;
            let range = NamedRangeRef {
                name: input.text()?,
                scope,
                sheet: sheet_handle(input, sheets)?,
                row_start: input.u32()?,
                col_start: input.u32()?,
                row_end: input.u32()?,
                col_end: input.u32()?,
            };

            let spelling = range.name.clone();
            self.bindings
                .names
                .insert(scope, key, &spelling, names::DefinedName::Range(range));
        }

        for _ in 0..input.count()? {
            let scope = if input.bool()? {
                Some(sheet_handle(input, sheets)?)
            } else {
                None
            };
            let name = input.text()?;
            let source = input.text()?;
            self.insert_transferred_named_formula(scope, name, source)?;
        }
        Ok(())
    }

    /// Reads the tables with their columns.
    fn read_tables(&mut self, input: &mut Reader<'_>) -> TransferResult<()> {
        let sheets = self.sheet_names.len();
        for _ in 0..input.count()? {
            let mut table = Table {
                id: input.text()?,
                name: input.text()?,
                sheet: sheet_handle(input, sheets)?,
                row_start: input.u32()?,
                col_start: input.u32()?,
                row_end: input.u32()?,
                col_end: input.u32()?,
                header_row: input.bool()?,
                totals_row: input.bool()?,
                columns: Vec::new(),
            };

            for _ in 0..input.count()? {
                table.columns.push(TableColumn {
                    id: input.text()?,
                    name: input.text()?,
                    column: input.u32()?,
                });
            }

            self.bindings.tables.insert(table);
        }
        Ok(())
    }

    pub(crate) fn read_memory_state(bytes: TransferInput<'_>) -> TransferResult<Self> {
        let mut input = Reader::new(bytes, STORE_TAG)?;

        let mut store = Self::new();
        store.strings = input.strings()?;
        store.strings.epoch = store.strings.epoch.wrapping_add(1);

        for _ in 0..input.count()? {
            store.sheet_names.push(input.text()?);
            store.sheet_alive.push(input.bool()?);
        }

        let sheets = store.sheet_names.len();
        store.read_tab_order(&mut input)?;
        store.sheet_lookup = read_names(&mut input, sheets)?;
        store.sheet_ids = read_names(&mut input, sheets)?;
        if !store
            .objects
            .read_transfer(&store.sheet_ids, &input.text()?)
        {
            return Err("invalid transferred objects".into());
        }
        store.read_defined_names(&mut input)?;
        store.read_tables(&mut input)?;

        // The formulas below read the names' formulas, so bind them first.
        store.bind_name_definitions();

        store.graph = FormulaGraph::read_transfer(&mut input)?;
        store.mutation_revision = input.u64()?;
        store.volatile_serial = f64::from_bits(input.u64()?);
        store.random = RandomSource::from_state(input.u64()?);
        store.spill_owner_cell_limit = input.usize()?;
        store.set_storage_limits(input.usize()?, input.usize()?);
        if input.bool()? {
            let max_iterations = input.u32()?;
            let max_change = f64::from_bits(input.u64()?);
            let limits = IterationLimits::new(max_iterations, max_change)
                .ok_or("invalid transferred iteration limits")?;
            store.iteration = Some(Box::new(limits));
        }

        let sheets = input.count()?;

        if sheets != store.sheet_names.len() {
            return Err("invalid transferred sheet handles".into());
        }

        for sheet in (0..sheets).map(SheetHandle::from_index) {
            let mut data = SheetData::read_transfer(&mut input)?;

            for _ in 0..input.count()? {
                let row = input.u32()?;
                let column = input.u32()?;
                let entry = store.read_transfer_formula(&mut input, sheet, row, column)?;
                data.formulas
                    .insert((row, column), entry, sheet, &mut store.formula_slots);
            }

            store.sheets.push(data);
        }

        for _ in 0..input.count()? {
            let cell = AbsCellKey {
                sheet: sheet_handle(&mut input, sheets)?,
                row: input.u32()?,
                column: input.u32()?,
            };
            let formula = store
                .formula_id(cell)
                .ok_or("invalid transferred circular reference")?;
            store.circular.insert(formula);
        }
        store.circular_revision = input.u32()?;
        store.list_written_cells();

        input.finish()?;

        Ok(store)
    }
}

impl CellStore {
    /// Writes the defined names as `read_defined_names` reads them: the
    /// named ranges, then the named formulas.
    fn write_defined_names(&self, out: &mut Writer) {
        let ranges: Vec<_> = self
            .bindings
            .names
            .definitions()
            .filter_map(|(scope, key, definition)| match definition {
                names::DefinedName::Range(range) => Some((scope, key, range)),
                names::DefinedName::Formula(_) => None,
            })
            .collect();
        out.usize(ranges.len());

        for (scope, key, range) in ranges {
            out.bool(scope.is_some());
            if let Some(scope_sheet) = scope {
                out.u32(scope_sheet.raw());
            }

            out.text(&workbook_name_key(key));
            out.text(&range.name);
            out.u32(range.sheet.raw());
            out.u32(range.row_start);
            out.u32(range.col_start);
            out.u32(range.row_end);
            out.u32(range.col_end);
        }

        let formulas: Vec<names::FormulaSource<'_>> = self.named_formula_sources().collect();
        out.usize(formulas.len());
        for (scope, name, source) in formulas {
            out.bool(scope.is_some());
            if let Some(scope_sheet) = scope {
                out.u32(scope_sheet.raw());
            }
            out.text(name);
            out.text(source);
        }
    }

    /// Writes the tables with their columns, as `read_tables` reads them.
    fn write_tables(&self, out: &mut Writer) {
        out.usize(self.bindings.tables.len());

        for (_, table) in self.bindings.tables.iter() {
            out.text(&table.id);
            out.text(&table.name);
            out.u32(table.sheet.raw());
            out.u32(table.row_start);
            out.u32(table.col_start);
            out.u32(table.row_end);
            out.u32(table.col_end);
            out.bool(table.header_row);
            out.bool(table.totals_row);
            out.usize(table.columns.len());
            for column in &table.columns {
                out.text(&column.id);
                out.text(&column.name);
                out.u32(column.column);
            }
        }
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Export only live state, not allocator slack or a dependency-index cache.
    #[wasm_bindgen(js_name = exportMemoryState)]
    pub fn export_memory_state(&self) -> Vec<u8> {
        if self.loading_page != 0 || self.active_mutation_revision.is_some() {
            wasm_bindgen::throw_str("engine memory release requires an idle store");
        }

        // Every field is named, so a new one is written here or left out on purpose.
        let Self {
            sheets: _, // `write_sheets` below
            sheet_names,
            sheet_alive,
            sheet_order: _, // `tab_order` below
            sheet_lookup,
            sheet_ids,
            objects,
            strings,
            formula_slots: _, // as `sheets`
            graph,
            mutation_revision,
            volatile_serial,
            random,
            spill_owner_cell_limit,
            dense_cell_limit,
            local_paged_cell_limit,
            iteration,
            circular: _,          // `write_circular` below
            circular_revision: _, // as `circular`
            bindings: _,          // `write_defined_names` and `write_tables` below
            // Rebuilt when needed.
            formula_results: _,
            _formula_templates: _,
            regex_patterns: _,
            // Off in an idle store.
            loading_page: _,
            remote_load: _,
            active_mutation_revision: _,
            keep_circular_values: _,
            // The host sends these to the new store again.
            recalculation: _,
            conditional_rules: _,
            custom_functions: _,
            pivots: _,
            relationships: _,
            stored_tables: _,
        } = self;

        let mut out = Writer::new(STORE_TAG);
        out.strings(strings);
        out.usize(sheet_names.len());

        for (name, &alive) in sheet_names.iter().zip(sheet_alive) {
            out.text(name);
            out.bool(alive);
        }

        let order = self.tab_order();
        out.usize(order.len());
        for &handle in order.iter() {
            out.u32(handle.raw());
        }

        write_names(&mut out, sheet_lookup);
        write_names(&mut out, sheet_ids);
        out.text(&objects.as_transfer());
        self.write_defined_names(&mut out);
        self.write_tables(&mut out);

        graph.write_transfer(&mut out);
        out.u64(*mutation_revision);
        out.u64(volatile_serial.to_bits());
        out.u64(random.state());
        out.usize(*spill_owner_cell_limit);
        out.usize(*dense_cell_limit);
        out.usize(*local_paged_cell_limit);
        out.bool(iteration.is_some());
        if let Some(limits) = iteration {
            out.u32(limits.max_iterations());
            out.u64(limits.max_change().to_bits());
        }
        self.write_sheets(&mut out);
        self.write_circular(&mut out);

        out.0
    }

    fn write_sheets(&self, out: &mut Writer) {
        out.usize(self.sheets.len());
        for (sheet, data) in SheetHandle::enumerate(self.sheets.iter()) {
            data.write_transfer(out);
            out.usize(data.formulas.len());
            for ((row, column), entry) in data.formulas.iter(&self.formula_slots) {
                out.u32(row);
                out.u32(column);
                write_formula(out, entry, sheet, &self.written_names());
            }
        }
    }

    fn write_circular(&self, out: &mut Writer) {
        let cells: Vec<_> = self
            .circular
            .ids()
            .filter_map(|id| self.formula_slots.location(id))
            .collect();
        out.usize(cells.len());
        for cell in cells {
            out.u32(cell.sheet.raw());
            out.u32(cell.row);
            out.u32(cell.column);
        }
        out.u32(self.circular_revision);
    }

    /// Import into a fresh instance; failure never mutates the source store.
    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen(js_name = importMemoryState)]
    #[must_use]
    pub fn import_memory_state(bytes: js_sys::Uint8Array) -> Self {
        Self::read_memory_state(bytes).unwrap_or_else(|error| wasm_bindgen::throw_str(&error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pivot_memory_transfer_rebuilds_from_resent_definition_without_formula_sources() {
        use crate::store::pivot_tests::{PivotPayload, SUM};

        const KEY: usize = 0;
        const VALUE: usize = 1;
        let mut original = CellStore::new();
        let source = original.add_sheet(2, 10);
        let output = original.add_sheet(4, 10);
        original.set_string(source, 0, KEY, "Key", 0);
        original.set_string(source, 0, VALUE, "Value", 0);
        original.set_string(source, 1, KEY, "A", 0);
        original.set_number(source, 1, VALUE, 7.0, 0);
        let definition = PivotPayload {
            source,
            last_row: 1,
            last_col: VALUE,
            rows: &[KEY],
            value_field: VALUE,
            aggregations: &[SUM],
            ..PivotPayload::default()
        }
        .numbers();
        assert!(original.set_pivots(output, &definition, vec!["pivot".into()]));
        original.recompute_changed();
        assert_eq!(original.get_cell(output, 1, 1).num(), 7.0);

        let bytes = original.export_memory_state();
        let mut replacement = CellStore::read_memory_state(&bytes).expect("same-build transfer");

        assert!(replacement.sheets[SheetHandle::from_raw(output)]
            .formulas
            .is_empty());
        assert_eq!(replacement.formula_source(output, 0, 0), None);

        assert!(replacement.set_pivots(output, &definition, vec!["pivot".into()]));
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(output, 1, 1).num(), 7.0);

        replacement.set_number(source, 1, VALUE, 11.0, 0);
        replacement.recompute_changed();

        assert_eq!(replacement.get_cell(output, 1, 1).num(), 11.0);
    }

    #[test]
    fn memory_transfer_preserves_cached_results_and_rebuilds_dependencies() {
        let mut original = CellStore::new();
        original.add_sheet(2, 5);
        original.set_number(0, 0, 0, 41.0, 7);
        original.set_formula(0, 0, 1, "=A1+1", 3);
        original.set_formula(0, 1, 1, "=NOW()", 0);
        original.recompute_changed();

        let cached_time = original.get_cell(0, 1, 1).num();
        let bytes = original.export_memory_state();
        let mut replacement = CellStore::read_memory_state(&bytes).unwrap();

        assert_eq!(replacement.get_cell(0, 0, 0).style(), 7);
        assert_eq!(replacement.get_cell(0, 0, 1).num(), 42.0);
        assert_eq!(
            replacement.get_cell(0, 1, 1).num().to_bits(),
            cached_time.to_bits()
        );

        replacement.set_number(0, 0, 0, 99.0, 7);
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(0, 0, 1).num(), 100.0);
        assert_eq!(original.get_cell(0, 0, 1).num(), 42.0);
    }

    #[test]
    fn memory_transfers_after_the_sheet_a_cell_reference_targets_is_removed() {
        use crate::tests::support::shown;
        use crate::types::KIND_EMPTY;

        let mut original = CellStore::new();
        let home = original.add_sheet(1, 1);
        let other = original.add_sheet(1, 1);
        original.set_number(other, 0, 0, 7.0, 0);
        // A1 refers to the other sheet's A1, and keeps style 3.
        let reference = [other, 0, 0];
        assert_eq!(
            original.set_block_packed(
                home,
                0,
                0,
                1,
                1,
                &[KIND_EMPTY],
                &[0.0],
                b"",
                &[0],
                &[3],
                &[],
                Vec::new(),
                &[0],
                &reference,
            ),
            0
        );
        original.recompute_changed();
        assert_eq!(shown(&original, home, 0, 0), "7");

        assert!(original.remove_sheet(other));
        assert_eq!(shown(&original, home, 0, 0), "");
        assert_eq!(original.get_cell(home, 0, 0).style(), 3);

        let replacement =
            CellStore::read_memory_state(&original.export_memory_state()).expect("it transfers");
        assert_eq!(shown(&replacement, home, 0, 0), "");
    }

    #[test]
    fn memory_transfer_keeps_circular_references() {
        let mut original = CellStore::new();
        original.add_sheet(3, 2);
        original.set_formula(0, 0, 0, "=B1+1", 0);
        original.set_formula(0, 0, 1, "=A1+1", 0);
        original.set_formula(0, 1, 1, "=1+1", 0);
        original.recompute_changed();
        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).expect("it transfers");

        for store in [&mut original, &mut replacement] {
            store.set_formula(0, 0, 2, "=A1+5", 0);
            store.recompute_changed();
        }

        assert_eq!(original.get_cell(0, 0, 2).num(), 0.0);
        assert_eq!(replacement.get_cell(0, 0, 2).num(), 0.0);
        assert_eq!(replacement.circular_loops(), original.circular_loops());
        assert_eq!(
            replacement.circular_revision(),
            original.circular_revision()
        );
    }

    #[test]
    fn memory_transfer_keeps_hidden_rows_and_the_subtotals_that_read_them() {
        let mut original = CellStore::new();
        original.add_sheet(2, 4);
        for (row, value) in [1.0, 2.0, 4.0].into_iter().enumerate() {
            original.set_number(0, row, 0, value, 0);
        }
        original.set_formula(0, 0, 1, "=SUBTOTAL(109,A1:A3)", 0);
        // Code 9 skips only the filtered row, so the two kinds stay apart.
        original.set_formula(0, 1, 1, "=SUBTOTAL(9,A1:A3)", 0);
        original.recompute_changed();
        // Row 0 is hidden by hand. The filter keeps rows 0, 1 and 3 of the
        // four, so it hides row 2.
        assert!(original.set_row_visibility(0, &[0, 0], Some(vec![0, 1, 3])));

        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).unwrap();
        replacement.set_number(0, 1, 0, 8.0, 0);
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(0, 0, 1).num(), 8.0);
        assert_eq!(replacement.get_cell(0, 1, 1).num(), 9.0);

        assert!(replacement.set_row_visibility(0, &[], None));
        assert_eq!(replacement.get_cell(0, 0, 1).num(), 13.0);
    }

    #[test]
    fn memory_transfer_keeps_the_tab_order_of_three_d_references() {
        let mut original = CellStore::new();
        for (name, value) in [("First", 1.0), ("Middle", 10.0), ("Last", 100.0)] {
            let sheet = original.add_sheet(1, 1);
            original.set_sheet_name(sheet, name, name);
            original.set_number(sheet, 0, 0, value, 0);
        }
        let summary = original.add_sheet(1, 1);
        original.set_sheet_name(summary, "Summary", "Summary");
        assert!(original.set_sheet_order(&[0, 2, 1, 3]));
        original.set_formula(summary, 0, 0, "=SUM(First:Last!A1)", 0);
        original.recompute_changed();
        assert_eq!(original.get_cell(summary, 0, 0).num(), 101.0);

        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).unwrap();
        replacement.set_number(1, 0, 0, 20.0, 0);
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(summary, 0, 0).num(), 101.0);
        assert!(replacement.set_sheet_order(&[0, 1, 2, 3]));
        assert_eq!(replacement.get_cell(summary, 0, 0).num(), 121.0);
    }

    #[test]
    fn memory_transfer_continues_the_random_sequence_and_volatile_set() {
        let mut original = CellStore::new();
        original.add_sheet(2, 1);
        original.set_formula(0, 0, 1, "=RAND()", 0);
        original.recompute_changed();
        let cached_draw = original.get_cell(0, 0, 1).num();

        let bytes = original.export_memory_state();
        let mut replacement = CellStore::read_memory_state(&bytes).unwrap();
        for store in [&mut original, &mut replacement] {
            store.set_number(0, 0, 0, 1.0, 0);
            store.recompute_changed();
        }

        let next_draw = original.get_cell(0, 0, 1).num();
        assert_ne!(next_draw, cached_draw);
        assert_eq!(
            replacement.get_cell(0, 0, 1).num().to_bits(),
            next_draw.to_bits()
        );
    }

    #[test]
    fn memory_transfer_keeps_iterative_calculation() {
        let mut original = CellStore::new();
        original.add_sheet(2, 1);
        original.set_number(0, 0, 1, 1.0, 0);
        original.set_formula(0, 0, 0, "=A1+B1", 0);
        assert!(original.set_iterative_calculation(true, 3, 0.0));
        assert_eq!(original.get_cell(0, 0, 0).num(), 3.0);

        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).unwrap();
        replacement.set_number(0, 0, 1, 2.0, 0);
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(0, 0, 0).num(), 9.0);
    }

    #[test]
    fn memory_transfer_keeps_the_host_storage_limits() {
        let mut original = CellStore::new();
        original.set_storage_limits(4, 6);
        original.add_sheet(2, 2);

        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).unwrap();
        let local = replacement.add_sheet(2, 3);
        assert!(
            replacement.is_local_paged(local),
            "past the dense limit of 4"
        );
        assert!(
            replacement.try_add_sheet(1, 1).is_err(),
            "past the local limit of 6"
        );
    }

    #[test]
    fn memory_transfer_preserves_pending_rectangle_dirty_state() {
        const EDIT_ROWS: usize = 5000;
        let mut original = CellStore::new();
        original.add_sheet(3, EDIT_ROWS + 1);
        original.set_formula(0, 0, 1, "=SUM(A1:A5000)", 0);
        original.set_formula(0, 0, 2, "=\"survivor\"", 0);
        original.recompute_changed();
        crate::tests::support::write_number_column(&mut original, 0, 0, 0, &vec![1.0; EDIT_ROWS]);

        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).unwrap();

        assert_eq!(
            replacement.get_cell(0, 0, 2).string().as_deref(),
            Some("survivor")
        );
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(0, 0, 1).num(), EDIT_ROWS as f64);
        assert_eq!(
            replacement.get_cell(0, 0, 2).string().as_deref(),
            Some("survivor")
        );
    }

    #[test]
    fn memory_transfer_rejects_partial_payloads() {
        let mut original = CellStore::new();
        original.add_sheet(1, 1);
        original.set_number(0, 0, 0, 5.0, 0);
        let bytes = original.export_memory_state();

        for length in 0..bytes.len() {
            assert!(CellStore::read_memory_state(&bytes[..length]).is_err());
        }
    }

    /// A sheet handle that no transferred sheet has.
    const MISSING_SHEET: u32 = 9;

    /// Replace the `u32` that follows the last copy of `marker` in `bytes`.
    fn patch_u32_after(bytes: &mut [u8], marker: &[u8], value: u32) {
        let start = bytes
            .windows(marker.len())
            .rposition(|window| window == marker)
            .expect("marker in transfer")
            + marker.len();
        bytes[start..start + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn memory_transfer_rejects_a_tab_order_with_a_missing_sheet() {
        let mut original = CellStore::new();
        original.add_sheet(1, 1);
        original.add_sheet(1, 1);
        let mut bytes = original.export_memory_state();

        // The tab order follows the strings and the sheet names.
        let mut prefix = Writer::new(STORE_TAG);
        prefix.strings(&original.strings);
        prefix.usize(original.sheet_names.len());
        for (name, &alive) in original.sheet_names.iter().zip(&original.sheet_alive) {
            prefix.text(name);
            prefix.bool(alive);
        }
        prefix.usize(original.tab_order().len());
        let first_handle = prefix.0.len();
        bytes[first_handle..first_handle + 4].copy_from_slice(&MISSING_SHEET.to_le_bytes());

        assert!(CellStore::read_memory_state(&bytes).is_err());
    }

    #[test]
    fn memory_transfer_rejects_tables_and_named_ranges_on_a_missing_sheet() {
        let mut original = CellStore::new();
        original.add_sheet(2, 2);
        assert!(original.set_named_range("Budget", -1, 0, 0, 0, 1, 1));
        assert!(original.set_table(
            "table-id",
            "Sales",
            0,
            0,
            0,
            1,
            0,
            true,
            false,
            vec!["column-id".into()],
            vec!["Amount".into()],
        ));
        let bytes = original.export_memory_state();
        assert!(CellStore::read_memory_state(&bytes).is_ok());

        // A named range's sheet follows its name; a table's follows its name.
        for marker in [b"Budget".as_slice(), b"Sales".as_slice()] {
            let mut tampered = bytes.clone();
            patch_u32_after(&mut tampered, marker, MISSING_SHEET);
            assert!(CellStore::read_memory_state(&tampered).is_err());
        }
    }

    #[test]
    fn memory_transfer_keeps_link_values_out_of_the_tabs() {
        let mut original = CellStore::new();
        let report = original.add_sheet(1, 2);
        original.set_sheet_name(report, "report", "Report");
        let annual = original.add_external_sheet("Budget.xlsx", "Annual", 1, 1);
        original.set_number(annual, 0, 0, 7.0, 0);
        original.set_formula(report, 0, 0, "=[Budget.xlsx]Annual!A1", 0);
        original.set_formula(report, 1, 0, "=SHEETS()", 0);
        original.recompute_changed();

        let mut replacement =
            CellStore::read_memory_state(&original.export_memory_state()).unwrap();
        replacement.set_number(annual, 0, 0, 9.0, 0);
        replacement.recompute_changed();
        assert_eq!(replacement.get_cell(report, 0, 0).num(), 9.0);
        assert_eq!(replacement.get_cell(report, 1, 0).num(), 1.0);
        assert_eq!(
            replacement.add_external_sheet("Budget.xlsx", "Annual", 1, 1),
            annual
        );
    }
}
