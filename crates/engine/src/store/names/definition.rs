use super::*;

/// Returns `false` when the change removes the whole range.
pub(super) fn move_range_lines(range: &mut NamedRangeRef, shift: LineShift) -> bool {
    match shift.axis() {
        Axis::Row => carry_bounds(shift, &mut range.row_start, &mut range.row_end),
        Axis::Column => carry_bounds(shift, &mut range.col_start, &mut range.col_end),
    }
}

/// Returns whether the range moved; `None` when all its cells were deleted or pasted over.
pub(super) fn move_range_cells(range: &mut NamedRangeRef, edit: &CellMove) -> Option<bool> {
    let Some(area) = area_between(
        (range.row_start, range.col_start),
        (range.row_end, range.col_end),
    ) else {
        return Some(false);
    };

    let (sheet, after) = match edit.fate(range.sheet, area) {
        Fate::Kept => return Some(false),
        Fate::Lost => return None,
        Fate::Moved(sheet, after) => (sheet, after),
    };

    range.sheet = sheet;
    (range.row_start, range.col_start) = (after.first().row.index(), after.first().col.index());
    (range.row_end, range.col_end) = (after.last().row.index(), after.last().col.index());

    Some(true)
}

/// A formula is boxed, so a named range, the common definition, stays small in its name's list.
#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(in crate::store) enum DefinedName {
    Range(NamedRangeRef),
    Formula(Box<Definition>),
}

impl DefinedName {
    pub(in crate::store) fn tree(&self) -> Cow<'_, Ast> {
        match self {
            Self::Formula(formula) => Cow::Borrowed(&formula.ast),
            Self::Range(range) => Cow::Owned(Ast::AbsRange(
                SheetRef {
                    handle: range.sheet,
                },
                range.row_start,
                range.col_start,
                range.row_end,
                range.col_end,
                RangeFlags::ABSOLUTE,
            )),
        }
    }

    /// The name stays and reads `#REF!`, as in Excel.
    pub(super) fn lost(name: String) -> Self {
        let source = format!("={}", FormulaError::Ref.shown_text());

        Self::Formula(Box::new(Definition::parsed(name, source, Ast::InvalidRef)))
    }

    /// Returns whether the name reads differently.
    pub(super) fn follow_lines(&mut self, sheets: &[String], edit: AxisEdit) -> bool {
        let range = match self {
            Self::Formula(formula) => return formula.follow_edit(sheets, edit),
            Self::Range(range) if range.sheet != edit.edited_sheet => return false,
            Self::Range(range) => range,
        };
        let cells = |of: &NamedRangeRef| (of.row_start, of.col_start, of.row_end, of.col_end);
        let before = cells(range);

        if move_range_lines(range, edit.shift) {
            return cells(range) != before;
        }

        *self = Self::lost(std::mem::take(&mut range.name));
        true
    }

    /// Returns whether the name reads differently.
    pub(super) fn move_cells(&mut self, sheets: &[String], edit: &CellMove) -> bool {
        let range = match self {
            Self::Formula(formula) => return formula.move_cells(sheets, edit),
            Self::Range(range) => range,
        };
        if let Some(moved) = move_range_cells(range, edit) {
            return moved;
        }

        *self = Self::lost(std::mem::take(&mut range.name));
        true
    }
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(in crate::store) struct Definition {
    pub(super) name: String,
    /// The formula with its leading `=`, as the host reads it back.
    pub(super) source: String,
    /// This is `source` parsed, with its sheet references bound but its names as written. Row,
    /// column and sheet edits rewrite it.
    pub(super) ast: Ast,
    /// What reads of the name walk and evaluate: `ast` with its names bound and its LAMBDA
    /// parameters numbered, or `#NUM!` past [`EXPANSION_NODE_LIMIT`]. It is bound again after every
    /// name change, since a call binds only to a name that holds a formula.
    pub(super) expression: Ast,
    /// The formula has a relative reference or a table reference, so it reads differently from
    /// different cells.
    pub(super) positional: bool,
    /// The names in the formula count at their own sizes ([`read_size`]). This is 1 until it is
    /// worked out.
    pub(super) nodes: usize,
    /// The names in the formula don't count.
    pub(super) levels: usize,
    /// The formula uses a name or calls a function that may be one, so a read of it can come back
    /// to this name and needs a cycle guard.
    pub(super) follows_names: bool,
    /// The formula follows no names and is not one reference, so every read evaluates it as it is.
    pub(super) plain: bool,
    /// One past the largest row and column a relative reference names ([`relative_reach`], past the
    /// sheet when the formula uses another name): a cell whose row and column added to it stay in
    /// the sheet reads the formula in place. A formula that reads a table or holds a LAMBDA has
    /// [`NEVER_IN_PLACE`].
    pub(super) reach: (u32, u32),
    /// A workbook formula that uses a name some sheet defines in its own scope, directly or through
    /// other names, has these: its shape and facts can differ there. It is read in a copy marked
    /// for the reading sheet ([`shapes`]). A formula that reads alike everywhere pays only this one
    /// pointer.
    pub(super) sheet_shapes: Option<Box<SheetFacts>>,
    /// What the formulas using the name inherit, as the workbook reads it.
    pub(super) facts: NameFacts,
}

/// There is one pair for each sheet that defines a name in its own scope; any other sheet reads
/// [`Definition::facts`]. The facts are worked out when the names are bound, so a read never does
/// it again for each path to the name.
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(in crate::store) struct SheetFacts(pub(super) Vec<(SheetHandle, NameFacts)>);

impl Definition {
    /// `ast` is `source` parsed, with its sheets bound. The bind pass fills the rest.
    pub(super) fn parsed(name: String, source: String, ast: Ast) -> Self {
        Self {
            name,
            source,
            ast,
            expression: Ast::Missing,
            positional: false,
            nodes: 1,
            levels: 1,
            follows_names: true,
            plain: false,
            reach: NEVER_IN_PLACE,
            sheet_shapes: None,
            facts: NameFacts::default(),
        }
    }

    pub(super) const fn sheet_shapes(&self) -> bool {
        self.sheet_shapes.is_some()
    }

    pub(super) fn sheets_with_own_facts(&self) -> impl Iterator<Item = SheetHandle> + '_ {
        let by_sheet = self.sheet_shapes.iter();
        by_sheet.flat_map(|facts| facts.0.iter().map(|(sheet, _)| *sheet))
    }

    pub(super) fn facts_on(&self, sheet: SheetHandle) -> NameFacts {
        self.sheet_shapes
            .as_ref()
            .and_then(|by_sheet| {
                by_sheet
                    .0
                    .iter()
                    .find_map(|&(own, facts)| (own == sheet).then_some(facts))
            })
            .unwrap_or(self.facts)
    }
}

/// What the formulas using a name inherit from its formula. The facts are worked out when the names
/// are bound ([`CellStore::mark_definition_shapes`]), so the walks that bind a formula read one
/// byte per name instead of walking its formula.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct NameFacts(u8);

impl NameFacts {
    pub(crate) const ARRAY: Self = Self(1);
    pub(crate) const VOLATILE: Self = Self(1 << 1);
    pub(crate) const SPILL_REFS: Self = Self(1 << 2);
    pub(crate) const CALLS_SUBTOTAL: Self = Self(1 << 3);
    pub(crate) const CALLS_PIVOT_DATA: Self = Self(1 << 4);
    /// The functions that read a union, such as `Data!$A$1,Data!$A$3`, read the name as one.
    pub(crate) const UNION: Self = Self(1 << 5);

    pub(crate) const fn has(self, fact: Self) -> bool {
        self.0 & fact.0 != 0
    }

    pub(crate) const fn with(self, fact: Self, holds: bool) -> Self {
        if holds {
            Self(self.0 | fact.0)
        } else {
            self
        }
    }
}

pub(super) fn add_definition_memory(definition: &DefinedName, metadata: &mut MemoryOwnerStats) {
    match definition {
        DefinedName::Range(range) => {
            metadata.add_payload(range.name.len(), range.name.capacity());
        }
        DefinedName::Formula(formula) => {
            let bytes = size_of::<Definition>();
            metadata.add_payload(bytes, bytes);
            metadata.add_payload(formula.name.len(), formula.name.capacity());
            metadata.add_payload(formula.source.len(), formula.source.capacity());
            formula.ast.heap_memory_stats(metadata);
            formula.expression.heap_memory_stats(metadata);
        }
    }
}

pub(super) fn set_bound_expression(formula: &mut Definition, expression: Ast) {
    formula.expression = expression;
    formula.positional = is_positional(&formula.expression);
    let mut reads_tables = false;
    for_each_table_ref(&formula.expression, &mut |_| reads_tables = true);
    formula.follows_names = follows_names(&formula.expression);
    formula.plain = !formula.follows_names
        && reference_target(&formula.expression, SheetHandle::NONE, (0, 0)).is_none();
    formula.reach = if reads_tables || holds_lambda(&formula.expression) {
        NEVER_IN_PLACE
    } else {
        relative_reach(&formula.expression)
    };
    formula.levels = levels(&formula.expression);
    formula.nodes = 1;
}

impl Definition {
    pub(super) fn follow_edit(&mut self, sheets: &[String], edit: AxisEdit) -> bool {
        self.positional | self.rewrite(sheets, |ast| rewrite_axis(ast, edit))
    }

    /// The formula follows the block as a cell's does. Returns whether it reads differently.
    pub(super) fn move_cells(&mut self, sheets: &[String], edit: &CellMove) -> bool {
        self.positional | self.rewrite(sheets, |ast| move_cell_refs(ast, SheetHandle::NONE, edit))
    }

    /// Whether every relative reference, moved by that row and column, stays in the sheet.
    #[inline]
    pub(super) const fn fits_at(&self, (row, column): (u32, u32)) -> bool {
        row.saturating_add(self.reach.0) <= SHEET_ROWS
            && column.saturating_add(self.reach.1) <= SHEET_COLS
    }

    pub(super) fn placed(
        &self,
        sheet: SheetHandle,
        row: u32,
        column: u32,
        tables: &TableSlots,
    ) -> Box<Ast> {
        let mut tree = Box::new(self.expression.clone());
        translate_name_refs(&mut tree, row, column);

        resolve_structured_refs(
            &mut tree,
            sheet,
            row,
            column,
            &|written, at, at_row, at_col| {
                tables.bind(
                    written,
                    AbsCellKey {
                        sheet: at,
                        row: at_row,
                        column: at_col,
                    },
                )
            },
        );
        tree
    }

    /// The source follows a changed tree. A definition's table references stay unbound, so only
    /// sheet names are needed.
    pub(super) fn rewrite(
        &mut self,
        sheets: &[String],
        rewrite: impl FnOnce(&mut Ast) -> bool,
    ) -> bool {
        if !rewrite(&mut self.ast) {
            return false;
        }
        self.source = self.source_of(&self.ast, sheets, Spelling::Typed);
        true
    }

    pub(super) fn source_of(&self, ast: &Ast, sheets: &[String], spelling: Spelling) -> String {
        let names = WrittenNames {
            sheets,
            tables: None,
            names: None,
        };
        write_references_as(&self.source, ast, &names, spelling)
    }
}
