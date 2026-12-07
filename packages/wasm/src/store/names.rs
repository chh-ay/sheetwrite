//! Defined names: named ranges such as `Scale = Data!$C$1`, and names that
//! hold a formula, such as `Tax = 0.2`,
//! `Recent = OFFSET(Data!$A$1,COUNT(Data!$A:$A)-5,0,5)` or
//! `MYFN = LAMBDA(x,x+1)`.
//!
//! The store keeps one [`NameTable`] entry per name without case, holding the
//! name's definition in each scope. A formula holds the entry's id
//! ([`Ast::DefinedName`]) for each name it uses, defined yet or not, and
//! reads the definition through the table whenever it is evaluated or
//! walked: the sheet's own definition first, then the workbook's. A
//! definition change therefore rewrites no formula tree: the formulas that
//! use a changed name get their reads and flags again and recalculate
//! (`rebind_name_users`).
//!
//! As in Excel, relative references in a name's formula are relative to cell
//! A1, and a formula at C5 that uses the name reads them two columns right
//! and four rows down. Such a formula is read in place, its relative
//! references moved by the reading cell's row and column
//! ([`NameView::Shifted`]), while every moved reference stays in the sheet;
//! one that reads a table, holds a LAMBDA or would leave the sheet is placed
//! in a copy for that cell ([`NameView::Placed`]). Every other definition is
//! read as it is stored, by every formula that uses it.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustc_hash::FxHashMap;
use wasm_bindgen::prelude::*;

pub(crate) mod shapes;

use super::{workbook_name_key, CellStore};
use crate::calc::{
    bind_defined_names, for_each_table_ref, invalidate_sheet_refs, is_external_sheet, move_refs,
    moved_span, parse, parse_name, relative_reach, rename_sheet_refs, resolve_structured_refs,
    sheet_name_key, sheet_name_needs_quotes, shift_cols, shift_range, shift_rows,
    translate_name_refs, write_sheet_name, ArrayLiteral, Ast, NameId, NamedRangeRef, RefFlags,
    WrittenNames, SHEET_COLS, SHEET_ROWS,
};
use crate::cell_move::{move_cell_refs, CellMove};
use crate::eval::{current_formula_origin, read_shifted, shifted_cell, shifted_range};
use crate::formula_rewrite::write_references;
use crate::formula_slots::{FormulaId, FormulaStore};
use crate::graph::SheetFormulas;
use crate::memory::MemoryOwnerStats;
use crate::tables::TableSlots;
use crate::types::{
    AbsCellKey, CellRange, FormulaEntry, FormulaError, Value, FORMULA_RECURSION_LIMIT,
};

/// A visit of one node of a formula tree.
type AstVisit<'v> = dyn FnMut(&Ast) + 'v;

#[cfg(test)]
thread_local! {
    /// Reads of a defined name on this thread ([`NameScope::read`]). Tests
    /// read it to count how often names were expanded, which no value shows
    /// and a timing shows only unreliably.
    pub(crate) static NAME_READS: Cell<usize> = const { Cell::new(0) };
}

/// The formula sheet a name's definition is shifted as: no sheet, so a
/// row or column edit moves only the references that name their sheet. An
/// unqualified reference reads the sheet of the formula that uses the name.
const NO_SHEET: u32 = u32::MAX;

/// Most nodes one name's formula may have, counting the names in it at
/// their own size. Past it the name returns `#NUM!`, as a LET does past its
/// expansion limit, so a chain of names that each use the next twice cannot
/// grow the time to read it without bound.
const EXPANSION_NODE_LIMIT: usize = 65_536;

/// The reach of a formula that is never read in place: a table reference is
/// bound for the reading cell, and a LAMBDA's body runs where it is called,
/// outside the read.
const NEVER_IN_PLACE: (u32, u32) = (u32::MAX, u32::MAX);

/// The store's defined names, one entry per name without case, by
/// [`NameId`]. An entry is made the first time a definition or a formula
/// names it and is kept for the store's life, so an id in a formula tree
/// always finds its entry.
#[derive(Default)]
pub(crate) struct NameTable {
    /// The ids and entries, made with the first name, so a store without
    /// names keeps no table.
    parts: Option<Box<NameParts>>,
    /// Names that formulas used first while the store was only read, so no
    /// entry could be added: ids past the entries, with no definition.
    /// [`NameTable::settle`] adds their entries.
    unsettled: RefCell<Option<Box<UnsettledNames>>>,
}

#[derive(Default)]
struct NameParts {
    /// Ids by folded name ([`workbook_name_key`]).
    ids: FxHashMap<Box<str>, NameId>,
    entries: Vec<NameEntry>,
}

/// A name's folded key and the spelling that first named it.
type KeyAndSpelling = (Box<str>, Box<str>);

/// A definition with its scope: a sheet handle, or `None` for the workbook.
type ScopedDefinition = (Option<u32>, DefinedName);

/// A formula cell: its sheet, row and column.
type FormulaCell = (u32, u32, u32);

#[derive(Default)]
struct UnsettledNames {
    ids: FxHashMap<Box<str>, NameId>,
    /// In id order.
    names: Vec<KeyAndSpelling>,
}

/// One name. Its folded key is held once, by the id lookup; the entry folds
/// its spelling when it needs the key.
struct NameEntry {
    /// What a use writes back while no scope defines the name: the
    /// spelling of the first formula or definition that named it.
    spelling: Box<str>,
    /// The name's definitions, the workbook's and sheets' own. Most names
    /// have one.
    definitions: Vec<ScopedDefinition>,
    /// What the entry is doing besides holding definitions: whether a
    /// formula cell's walk is inside its formula, or the use it stands for.
    role: Cell<EntryRole>,
}

impl NameEntry {
    /// The name and sheet this entry stands for when it is a sheet-qualified
    /// use (`Sheet2!Rate`).
    const fn qualified(&self) -> Option<QualifiedUse> {
        match self.role.get() {
            EntryRole::Qualifies(qualified) => Some(qualified),
            EntryRole::Idle | EntryRole::FollowedBy(_) => None,
        }
    }
}

/// An entry's role while formulas read it. One field holds both cases, as
/// a qualified use has no definitions of its own, so no walk ever follows
/// it; the entry stays the size it was.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EntryRole {
    /// A name no formula's walk is inside.
    Idle,
    /// The formula cell whose walk is inside this name's formula. A name
    /// met again inside its own formula, for the same cell, reads as
    /// undefined.
    FollowedBy(FormulaCell),
    /// A sheet-qualified use, which reads its name as on that sheet.
    Qualifies(QualifiedUse),
}

/// A use of a name qualified by a sheet of the workbook, as in
/// `'5 Day Roll'!RollLiquids`: it reads the name as a formula on that
/// sheet does, the sheet's own definition first, then the workbook's.
#[derive(Clone, Copy, PartialEq, Eq)]
struct QualifiedUse {
    name: NameId,
    /// The sheet handle, or [`NO_SHEET`] once the sheet is removed: the
    /// use then reads `#REF!`, as in Excel.
    sheet: u32,
}

/// Joins the sheet handle and the name's key in the key of a qualified
/// use. No name or sheet handle holds it, and unlike `!`, which a linked
/// workbook's names hold, it marks no link.
const QUALIFIED_KEY_SEPARATOR: char = '\u{1}';

/// A name whose formula a cell is reading, and the cell that read it
/// before, to put back when the read ends.
type FollowedName<'a> = (&'a NameEntry, EntryRole);

/// A definition's scope, its name's spelling, and the definition.
pub(super) type DefinitionRow<'a> = (Option<u32>, &'a str, &'a DefinedName);

/// What [`NameTable::retain`] asks of each definition: its scope, its name's
/// spelling, and the definition, which it may change; `false` drops it.
pub(super) type KeepDefinition<'k> = dyn FnMut(Option<u32>, &str, &mut DefinedName) -> bool + 'k;

/// A named formula's scope, name and formula text.
pub(super) type FormulaSource<'a> = (Option<u32>, &'a str, &'a str);

/// A name's definition in one scope. A formula is boxed, so a named range,
/// the common definition, stays small in its name's list.
pub(super) enum DefinedName {
    Range(NamedRangeRef),
    Formula(Box<Definition>),
}

pub(super) struct Definition {
    name: String,
    /// The formula with its leading `=`, as the host reads it back.
    source: String,
    /// `source` parsed, with its sheet references bound. Its names stay as
    /// written; row, column and sheet edits rewrite it.
    ast: Ast,
    /// `ast` with its names bound to the table, its LAMBDA parameters
    /// numbered, and `#NUM!` in its place past [`EXPANSION_NODE_LIMIT`]:
    /// what reads of the name walk and evaluate. Bound again after every
    /// name change, since a call binds only to a name that holds a formula.
    expression: Ast,
    /// Whether the formula reads differently from different cells: it has a
    /// relative reference or a table reference.
    positional: bool,
    /// The nodes a read of `expression` walks, counting the names in it at
    /// their own sizes; worked out when the formulas are bound.
    nodes: Cell<Option<usize>>,
    /// Whether `expression` uses a name or calls a function that may be one,
    /// so a read of it can come back to this name; a read of any other
    /// formula needs no cycle guard.
    follows_names: bool,
    /// Whether every read of `expression` evaluates it as it is: it follows
    /// no names and is not one reference.
    plain: bool,
    /// One past the largest row and column a relative reference of
    /// `expression` names ([`relative_reach`], past the sheet when it uses
    /// another name): a cell whose row and column added to it stay in the
    /// sheet reads the formula in place. [`NEVER_IN_PLACE`] for a formula
    /// that reads a table or holds a LAMBDA.
    reach: (u32, u32),
    /// `Some` when a name `expression` uses can have another shape or facts
    /// on some sheet than the ones worked out for it: a workbook formula
    /// that uses a name some sheet defines in its own scope, directly or
    /// through other names. Such a formula is read in a copy whose name
    /// shapes are marked for the reading sheet ([`shapes`]), and this holds
    /// its facts as each sheet with names of its own reads it. A formula
    /// that reads alike everywhere pays only this one pointer.
    sheet_shapes: Option<Box<SheetFacts>>,
    /// What the formula does that the formulas using the name inherit,
    /// worked out when the names are bound, as the workbook reads it.
    facts: NameFacts,
}

/// The facts of a formula with [`Definition::sheet_shapes`] as each sheet
/// that defines a name in its own scope reads it: `(sheet, facts)` pairs.
/// Any other sheet reads [`Definition::facts`]. Worked out once per sheet
/// when the names are bound, so a read never works them out again for each
/// path to the name.
#[derive(Default, PartialEq, Eq)]
pub(super) struct SheetFacts(Vec<(u32, NameFacts)>);

impl Definition {
    /// Whether the formula reads differently on some sheet; see
    /// [`Self::sheet_shapes`].
    const fn sheet_shapes(&self) -> bool {
        self.sheet_shapes.is_some()
    }

    /// The facts of the formula as a formula on `sheet` reads it.
    fn facts_on(&self, sheet: u32) -> NameFacts {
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

/// What a name's formula does that the formulas using the name inherit:
/// whether it evaluates to an array, calls a volatile function, has a spill
/// or runtime reference, calls SUBTOTAL or GETPIVOTDATA, or is a union of
/// areas. Worked out once per definition when the names are bound
/// ([`CellStore::mark_definition_shapes`]), so the walks that bind a formula
/// read one byte per name instead of reading and walking its formula.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NameFacts(u8);

impl NameFacts {
    pub(crate) const ARRAY: Self = Self(1);
    pub(crate) const VOLATILE: Self = Self(1 << 1);
    pub(crate) const SPILL_REFS: Self = Self(1 << 2);
    pub(crate) const CALLS_SUBTOTAL: Self = Self(1 << 3);
    #[cfg(feature = "analysis")]
    pub(crate) const CALLS_PIVOT_DATA: Self = Self(1 << 4);
    /// The formula is a union of areas, such as `Data!$A$1,Data!$A$3`, so
    /// the functions that read a union read the name as one.
    pub(crate) const UNION: Self = Self(1 << 5);

    pub(crate) const fn has(self, fact: Self) -> bool {
        self.0 & fact.0 != 0
    }

    /// These facts, with `fact` added when it `holds`.
    pub(crate) const fn with(self, fact: Self, holds: bool) -> Self {
        if holds {
            Self(self.0 | fact.0)
        } else {
            self
        }
    }
}

/// What a defined name stands for in the formula being read.
enum NameView<'a> {
    /// No definition for the formula's sheet: `#NAME?`. A name met again
    /// inside its own formula reads as undefined too.
    Undefined,
    /// A name of a linked workbook that the link does not hold: `#REF!`, as
    /// in Excel.
    Linked,
    /// A range. A name whose formula is one cell or range reference reads as
    /// one, so functions that take a reference accept it.
    Range(CellRange),
    /// The name's formula, the same for every cell that reads it. It reads
    /// unqualified references on the sheet of the formula that uses it.
    Formula(&'a Ast),
    /// The name's formula, read with its relative references moved by the
    /// reading cell's row and column.
    Shifted(&'a Ast, (u32, u32)),
    /// The name's formula placed in a copy for the cell that reads it.
    Placed(Box<Ast>),
}

/// What a defined name stands for when it is read with no guard and no copy
/// ([`NameScope::in_place`]).
pub(crate) enum InPlace<'a> {
    /// A named range.
    Range(CellRange),
    /// The name's formula, the same for every cell that reads it.
    Formula(&'a Ast),
    /// The name's formula, read with its relative references moved by this
    /// row and column, the reading cell's.
    Shifted(&'a Ast, (u32, u32)),
}

const fn range_cells(range: &NamedRangeRef) -> CellRange {
    CellRange::new(
        range.sheet,
        range.row_start,
        range.col_start,
        range.row_end,
        range.col_end,
    )
}

/// One read of a defined name by a formula ([`NameScope::read`]). While it
/// lives, a use of the name inside the name's own formula, for the same
/// cell, reads as undefined; dropping it ends that.
pub(crate) struct NameRead<'a> {
    view: NameView<'a>,
    followed: Option<FollowedName<'a>>,
}

impl<'a> NameRead<'a> {
    const fn unguarded(view: NameView<'a>) -> Self {
        Self {
            view,
            followed: None,
        }
    }

    /// The name's formula: as defined, or placed in a copy for the reading
    /// cell; `None` for a range or an undefined name. A shifted formula comes
    /// as defined, so this serves walks of its shape and of the functions it
    /// calls; what reads its references goes through [`Self::with_formula`].
    pub(crate) fn formula(&self) -> Option<&Ast> {
        match &self.view {
            NameView::Formula(expression) | NameView::Shifted(expression, _) => Some(expression),
            NameView::Placed(expression) => Some(expression),
            NameView::Undefined | NameView::Linked | NameView::Range(_) => None,
        }
    }

    /// `read` of the name's formula with its references where the reading
    /// cell reads them: a shifted formula under its shift, a placed copy
    /// under none (it is placed already), and a formula every cell reads
    /// alike under the enclosing shift, which moves none of its references.
    /// `None` for a range or an undefined name.
    pub(crate) fn with_formula<T>(&self, read: impl FnOnce(&Ast) -> T) -> Option<T> {
        match &self.view {
            NameView::Formula(expression) => Some(read(expression)),
            NameView::Shifted(expression, shift) => Some(read_shifted(*shift, || read(expression))),
            NameView::Placed(expression) => Some(read_shifted((0, 0), || read(expression))),
            NameView::Undefined | NameView::Linked | NameView::Range(_) => None,
        }
    }

    /// The name's formula in a copy placed for the reading cell, for a
    /// rewrite that evaluates the copy in the name's place.
    pub(crate) fn placed_formula(&self) -> Option<Ast> {
        match &self.view {
            NameView::Formula(expression) => Some((*expression).clone()),
            NameView::Shifted(expression, (row, col)) => {
                let mut placed = (*expression).clone();
                translate_name_refs(&mut placed, *row, *col);
                Some(placed)
            }
            NameView::Placed(expression) => Some((**expression).clone()),
            NameView::Undefined | NameView::Linked | NameView::Range(_) => None,
        }
    }

    /// The range the name stands for, also when its formula is one
    /// reference.
    pub(crate) const fn range(&self) -> Option<CellRange> {
        match &self.view {
            NameView::Range(range) => Some(*range),
            NameView::Undefined
            | NameView::Linked
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }

    /// The error an undefined name is: `#NAME?`, or `#REF!` for a linked
    /// workbook's name the link does not hold.
    pub(crate) const fn error(&self) -> Option<FormulaError> {
        match &self.view {
            NameView::Undefined => Some(FormulaError::Name),
            NameView::Linked => Some(FormulaError::Ref),
            NameView::Range(_)
            | NameView::Formula(_)
            | NameView::Shifted(..)
            | NameView::Placed(_) => None,
        }
    }
}

impl Drop for NameRead<'_> {
    fn drop(&mut self) {
        if let Some((entry, previous)) = self.followed {
            entry.role.set(previous);
        }
    }
}

/// What formulas bind defined names and table references to: the name
/// table, and the table slots, which also place a name's table references.
/// One part of the store, so a [`NameScope`] borrows it as one word.
#[derive(Default)]
pub(crate) struct Bindings {
    pub(crate) names: NameTable,
    pub(crate) tables: TableSlots,
}

/// A walk over a name's formula, read through the scope of the formula that
/// uses the name; see [`NameScope::formula_satisfies_family`].
pub(crate) type FormulaTest = fn(&Ast, NameScope<'_>) -> bool;

/// The formula a walk is in, for reading the defined names of its tree: the
/// store's [`Bindings`] and the formula's sheet, which picks each name's
/// scope. It borrows only that part of the store, so an edit can walk the
/// formulas of its sheets while it holds it. Two words, so WebAssembly
/// passes it in registers, not in memory.
#[derive(Clone, Copy)]
pub(crate) struct NameScope<'a> {
    bindings: &'a Bindings,
    pub(crate) sheet: u32,
}

impl<'a> NameScope<'a> {
    pub(crate) const fn new(bindings: &'a Bindings, sheet: u32) -> Self {
        Self { bindings, sheet }
    }

    pub(crate) const fn table(self) -> &'a NameTable {
        &self.bindings.names
    }

    /// The table slots, which place a name's table references.
    pub(crate) const fn tables(self) -> &'a TableSlots {
        &self.bindings.tables
    }

    /// The facts of the name `id` for this sheet: a range's (an array when
    /// it has more than one cell), its formula's as worked out for this
    /// sheet when the names were bound, or none while it is undefined.
    #[inline]
    pub(crate) fn facts(self, id: NameId) -> NameFacts {
        let Some((entry, on)) = self.table().entry_on(id, self.sheet) else {
            return NameFacts::default();
        };
        match NameTable::definition_for(entry, on) {
            None => NameFacts::default(),
            Some(DefinedName::Range(range)) => NameFacts::default().with(
                NameFacts::ARRAY,
                range.row_start != range.row_end || range.col_start != range.col_end,
            ),
            Some(DefinedName::Formula(formula)) => formula.facts_on(self.sheet),
        }
    }

    /// What `id` stands for when it can be read with no cycle guard and no
    /// copy: a named range, or a formula that follows no names and is not
    /// one reference, read alike by every cell or moved by the cell being
    /// read's row and column without leaving the sheet. What evaluation and
    /// the walks that bind a formula read without [`Self::read`]; inline,
    /// since they meet it at every use of a name.
    #[inline]
    pub(crate) fn in_place(self, id: NameId) -> Option<InPlace<'a>> {
        let (entry, on) = self.table().entry_on(id, self.sheet)?;
        match NameTable::definition_for(entry, on)? {
            DefinedName::Range(range) => Some(InPlace::Range(range_cells(range))),
            DefinedName::Formula(formula) if formula.plain => {
                if !formula.positional {
                    return Some(InPlace::Formula(&formula.expression));
                }
                let origin = current_formula_origin().unwrap_or_default();
                formula
                    .fits_at(origin)
                    .then_some(InPlace::Shifted(&formula.expression, origin))
            }
            DefinedName::Formula(_) => None,
        }
    }

    /// The cells `id` names for the cell being read, when it names a range
    /// or a formula that is one reference. Out of line, so a walk that only
    /// asks for a range keeps no [`NameRead`] in its own frame: on
    /// WebAssembly a local held in memory gives the whole function a stack
    /// frame, on every path. The `_family` suffix keeps wasm-opt from
    /// inlining it back.
    #[inline(never)]
    pub(crate) fn range_family(self, id: NameId) -> Option<CellRange> {
        self.read(id).range()
    }

    /// Whether `test` holds for the formula `id` holds, as
    /// [`NameRead::formula`] gives it, read through this scope; `false` for
    /// a range or an undefined name. Out of line, as [`Self::range_family`]
    /// is, for the walks that look through a name's formula. `test` is a
    /// function, not a closure, so the walk keeps nothing in memory for it.
    #[inline(never)]
    pub(crate) fn formula_satisfies_family(self, id: NameId, test: FormulaTest) -> bool {
        self.read(id)
            .formula()
            .is_some_and(|expression| test(expression, self))
    }

    /// Read the name `id` for the formula on [`Self::sheet`] at the cell that
    /// is being evaluated or bound (`current_formula_origin`). Out of line:
    /// every walk that meets a name calls it. A formula that can come back
    /// to its name, or that must be placed in a copy, takes the cold
    /// [`Self::guarded_read`].
    #[inline(never)]
    pub(crate) fn read(self, id: NameId) -> NameRead<'a> {
        #[cfg(test)]
        NAME_READS.with(|reads| reads.set(reads.get() + 1));
        let Some((entry, on)) = self.table().entry_on(id, self.sheet) else {
            return NameRead::unguarded(if self.table().unsettled_is_linked(id) {
                NameView::Linked
            } else {
                NameView::Undefined
            });
        };
        let view = match NameTable::definition_for(entry, on) {
            None if entry.spelling.contains('!') => NameView::Linked,
            None => NameView::Undefined,
            Some(DefinedName::Range(range)) => NameView::Range(range_cells(range)),
            Some(DefinedName::Formula(formula)) if formula.follows_names => {
                return self.guarded_read(entry, formula)
            }
            Some(DefinedName::Formula(formula)) => match self.view_in_place(formula) {
                Some(view) => view,
                None => return self.guarded_read(entry, formula),
            },
        };
        NameRead::unguarded(view)
    }

    /// What `formula` stands for at the cell being read when it needs no
    /// copy: a range when it is one reference, else the formula, shifted
    /// when it is positional. `None` when it must be placed in a copy.
    fn view_in_place(self, formula: &'a Definition) -> Option<NameView<'a>> {
        if shapes::read_in_copy(formula) {
            return None;
        }
        let shift = if formula.positional {
            let origin = current_formula_origin().unwrap_or_default();
            if !formula.fits_at(origin) {
                return None;
            }
            origin
        } else {
            (0, 0)
        };
        Some(
            match reference_target(&formula.expression, self.sheet, shift) {
                Some(range) => NameView::Range(range),
                None if formula.positional => NameView::Shifted(&formula.expression, shift),
                None => NameView::Formula(&formula.expression),
            },
        )
    }

    /// The read of a formula that follows names, guarded so that a use of
    /// the name inside its own formula, for the same cell, reads as
    /// undefined, or of one placed in a copy for the cell being read.
    #[cold]
    #[inline(never)]
    fn guarded_read(self, entry: &'a NameEntry, formula: &'a Definition) -> NameRead<'a> {
        let (row, col) = current_formula_origin().unwrap_or_default();
        let cell = (self.sheet, row, col);
        if formula.follows_names && entry.role.get() == EntryRole::FollowedBy(cell) {
            return NameRead::unguarded(NameView::Undefined);
        }
        let mut view = self.view_in_place(formula).unwrap_or_else(|| {
            let placed = formula.placed(self.sheet, row, col, self.tables());
            reference_target(&placed, self.sheet, (0, 0))
                .map_or(NameView::Placed(placed), NameView::Range)
        });
        let followed = (formula.follows_names && !matches!(view, NameView::Range(_)))
            .then(|| (entry, entry.role.replace(EntryRole::FollowedBy(cell))));
        // With the guard up, marking the copy can read the names in it.
        if let NameView::Placed(tree) = &mut view {
            shapes::mark_copy(tree, formula, self);
        }
        NameRead { view, followed }
    }

    /// What a use of `id` writes, as [`NameTable::write_spelling`] does.
    #[cfg(feature = "analysis")]
    pub(crate) fn spelling(self, id: NameId) -> String {
        let mut out = String::new();
        self.table().write_spelling(id, &[], &mut out);
        out
    }

    /// The formula the name `id` holds for this sheet, as it is defined.
    #[cfg(feature = "analysis")]
    fn formula(self, id: NameId) -> Option<&'a Ast> {
        let (entry, on) = self.table().entry_on(id, self.sheet)?;
        match NameTable::definition_for(entry, on)? {
            DefinedName::Formula(formula) => Some(&formula.expression),
            DefinedName::Range(_) => None,
        }
    }

    /// The expression that a LET binding's use or a defined name stands
    /// for, through any number of them: what a function argument such as
    /// `MAP(A1:A3,MYFN)` passes. A name's formula is read as it is defined:
    /// placing it for a cell moves its references, not its shape.
    #[cfg(feature = "analysis")]
    pub(crate) fn bound_value<'t>(self, ast: &'t Ast) -> &'t Ast
    where
        'a: 't,
    {
        let mut expression = ast;
        for _ in 0..FORMULA_RECURSION_LIMIT {
            expression = match expression {
                Ast::LetSlot {
                    expression: bound, ..
                } => bound,
                Ast::DefinedName(id, _) => match self.formula(*id) {
                    Some(formula) => formula,
                    None => return expression,
                },
                Ast::Num(_)
                | Ast::Str(_)
                | Ast::Bool(_)
                | Ast::Error(_)
                | Ast::Missing
                | Ast::Parameter { .. }
                | Ast::Lambda(_)
                | Ast::RegexPattern(_)
                | Ast::Name(_)
                | Ast::UnresolvedStructured(_)
                | Ast::Structured(_)
                | Ast::Cell(..)
                | Ast::SheetCell(..)
                | Ast::AbsCell(..)
                | Ast::Range(..)
                | Ast::SheetRange(..)
                | Ast::AbsRange(..)
                | Ast::SheetSpan(_)
                | Ast::InvalidRef
                | Ast::Func(..)
                | Ast::UnknownFunc(..)
                | Ast::Bin(..)
                | Ast::Cmp(..)
                | Ast::Neg(..)
                | Ast::Pos(..)
                | Ast::Percent(..)
                | Ast::LetName { .. }
                | Ast::Array { .. } => return expression,
            };
        }
        expression
    }
}

impl NameTable {
    /// The id of `key`, a folded name, making its entry with `spelling` when
    /// the table has none.
    fn intern(&self, key: String, spelling: &str) -> Option<NameId> {
        if let Some(id) = self.id(&key) {
            return Some(id);
        }
        let mut pending = self.unsettled.try_borrow_mut().ok()?;
        let unsettled = pending.get_or_insert_with(Box::default);
        if let Some(&id) = unsettled.ids.get(key.as_str()) {
            return Some(id);
        }
        let id = NameId::at(self.entries().len() + unsettled.names.len())?;
        let boxed_key: Box<str> = key.into_boxed_str();
        unsettled.names.push((boxed_key.clone(), spelling.into()));
        unsettled.ids.insert(boxed_key, id);
        Some(id)
    }

    /// The id of the use of `key`, a folded name, qualified by the sheet
    /// `sheet` and written `written` (`Sheet2!Rate`), making its entry and
    /// the name's when the table has none.
    fn intern_qualified(
        &self,
        sheet: u32,
        key: String,
        spelling: &str,
        written: &str,
    ) -> Option<NameId> {
        let qualified_key = format!("{sheet}{QUALIFIED_KEY_SEPARATOR}{key}");
        self.intern(key, spelling)?;
        self.intern(qualified_key, written)
    }

    /// Add the entries of the names formulas used first while the store
    /// was only read. Every change to the table settles first, so an
    /// unsettled id is always the next entry's.
    fn settle(&mut self) {
        let Some(unsettled) = self.unsettled.get_mut().take() else {
            return;
        };
        let parts = self.parts.get_or_insert_with(Box::default);
        // Most workbooks have a few names: the first entries take only the
        // room they need, later ones grow the list as usual.
        if parts.entries.capacity() == 0 {
            parts.entries.reserve_exact(unsettled.names.len());
        }
        for ((key, spelling), index) in unsettled.names.into_iter().zip(parts.entries.len()..) {
            let Some(id) = NameId::at(index) else {
                return;
            };
            // A qualified use comes after its name, which is settled first.
            let qualified =
                key.split_once(QUALIFIED_KEY_SEPARATOR)
                    .and_then(|(sheet, name_key)| {
                        Some(QualifiedUse {
                            name: *parts.ids.get(name_key)?,
                            sheet: sheet.parse().ok()?,
                        })
                    });
            parts.entries.push(NameEntry {
                spelling,
                definitions: Vec::new(),
                role: Cell::new(qualified.map_or(EntryRole::Idle, EntryRole::Qualifies)),
            });
            parts.ids.insert(key, id);
        }
    }

    /// The entry whose definitions a use of `id` in a formula on `sheet`
    /// reads, and the sheet that picks among them: for a sheet-qualified
    /// use, its name and that sheet. A use whose sheet was removed keeps
    /// its own entry, which has no definitions and reads `#REF!`.
    #[inline]
    fn entry_on(&self, id: NameId, sheet: u32) -> Option<(&NameEntry, u32)> {
        let Some(entry) = self.entry(id) else {
            // A use bound while the store was only read: its name may be
            // defined already.
            let qualified = self.unsettled_qualified(id)?;
            return Some((self.entry(qualified.name)?, qualified.sheet));
        };
        match entry.qualified() {
            Some(QualifiedUse { name, sheet: own }) if own != NO_SHEET => {
                Some((self.entry(name)?, own))
            }
            Some(_) | None => Some((entry, sheet)),
        }
    }

    /// The name and sheet of `id` when it is a sheet-qualified use, settled
    /// or not.
    fn qualified_use(&self, id: NameId) -> Option<QualifiedUse> {
        match self.entry(id) {
            Some(entry) => entry.qualified(),
            None => self.unsettled_qualified(id),
        }
    }

    /// The name and sheet of the unsettled use `id` from its key, when its
    /// name is settled.
    #[cold]
    fn unsettled_qualified(&self, id: NameId) -> Option<QualifiedUse> {
        let unsettled = self.unsettled.try_borrow().ok()?;
        let index = id.index().checked_sub(self.entries().len())?;
        let (key, _) = unsettled.as_deref()?.names.get(index)?;
        let (sheet, name_key) = key.split_once(QUALIFIED_KEY_SEPARATOR)?;
        Some(QualifiedUse {
            name: self.id(name_key)?,
            sheet: sheet.parse().ok()?,
        })
    }

    /// Make the uses qualified by the removed sheet `handle` read `#REF!`,
    /// adding the keys of the names they read to `changed`, so the formulas
    /// that use them are read again.
    pub(super) fn forget_qualifying_sheet(&self, handle: u32, changed: &mut Vec<String>) {
        let mut names = Vec::new();
        for entry in self.entries() {
            if let Some(qualified) = entry.qualified().filter(|use_| use_.sheet == handle) {
                entry.role.set(EntryRole::Qualifies(QualifiedUse {
                    sheet: NO_SHEET,
                    ..qualified
                }));
                names.push(qualified.name);
            }
        }
        for name in names {
            if let Some(entry) = self.entry(name) {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// The sheet-qualified uses of the names `ids`, which read them.
    fn qualified_uses_of(&self, ids: &[NameId]) -> Vec<NameId> {
        self.entries()
            .iter()
            .zip(0..)
            .filter_map(|(entry, index)| {
                let qualified = entry.qualified()?;
                ids.contains(&qualified.name)
                    .then(|| NameId::at(index))
                    .flatten()
            })
            .collect()
    }

    /// The table with every used name settled, for a change.
    pub(super) fn settled(&mut self) -> &mut Self {
        self.settle();
        self
    }

    /// The entries, by id; none before the first name.
    fn entries(&self) -> &[NameEntry] {
        self.parts.as_deref().map_or(&[], |parts| &parts.entries)
    }

    /// The entries to change in place; none before the first name.
    fn entries_mut(&mut self) -> &mut [NameEntry] {
        match self.parts.as_deref_mut() {
            Some(parts) => &mut parts.entries,
            None => &mut [],
        }
    }

    /// Whether the unsettled name `id` is a linked workbook's.
    fn unsettled_is_linked(&self, id: NameId) -> bool {
        self.unsettled_key_holds(id, '!')
    }

    /// Whether the key of the unsettled name `id` holds `marker`.
    fn unsettled_key_holds(&self, id: NameId, marker: char) -> bool {
        self.unsettled.try_borrow().is_ok_and(|unsettled| {
            let names = unsettled
                .as_deref()
                .map_or(&[][..], |pending| &pending.names);
            id.index()
                .checked_sub(self.entries().len())
                .and_then(|index| names.get(index))
                .is_some_and(|(key, _)| key.contains(marker))
        })
    }

    /// Whether a use of `id` is qualified by a sheet of this workbook, as
    /// `Sheet2!Rate` is, so a sheet rename rewrites its text.
    pub(crate) fn is_sheet_qualified(&self, id: NameId) -> bool {
        self.entry(id).map_or_else(
            || self.unsettled_key_holds(id, QUALIFIED_KEY_SEPARATOR),
            |entry| entry.qualified().is_some(),
        )
    }

    /// Whether a use of `id` is written with a qualifier: a sheet's of this
    /// workbook, or another workbook's (`Budget.xlsx!Total`).
    pub(crate) fn is_written_qualified(&self, id: NameId) -> bool {
        self.is_sheet_qualified(id)
            || self.entry(id).map_or_else(
                || self.unsettled_is_linked(id),
                |entry| entry.spelling.contains('!'),
            )
    }

    /// Whether `ast` uses a name qualified by the sheet `handle`.
    pub(crate) fn uses_qualifying_sheet(&self, ast: &Ast, handle: u32) -> bool {
        let qualifies = |id: NameId| {
            self.qualified_use(id)
                .is_some_and(|qualified| qualified.sheet == handle)
        };
        let mut found = false;
        walk(ast, &mut |node| {
            found |= matches!(node, Ast::DefinedName(id, _) if qualifies(*id));
        });
        found
    }

    fn id(&self, key: &str) -> Option<NameId> {
        self.parts.as_deref()?.ids.get(key).copied()
    }

    fn entry(&self, id: NameId) -> Option<&NameEntry> {
        self.entries().get(id.index())
    }

    /// Whether `id` holds a formula for a formula on `sheet`, so a call of it
    /// calls that formula's value.
    fn holds_formula(&self, id: NameId, sheet: u32) -> bool {
        self.entry_on(id, sheet).is_some_and(|(entry, on)| {
            matches!(
                Self::definition_for(entry, on),
                Some(DefinedName::Formula(_))
            )
        })
    }

    /// The id of the name written `name` when it holds a formula for a
    /// formula on `sheet`.
    #[cfg(feature = "analysis")]
    pub(crate) fn formula_id(&self, name: &str, sheet: u32) -> Option<NameId> {
        let id = self.id(&workbook_name_key(name))?;
        self.holds_formula(id, sheet).then_some(id)
    }

    /// The definition of `id` in exactly `scope`.
    fn defined_at(&self, scope: Option<u32>, id: NameId) -> Option<&DefinedName> {
        self.entry(id)?
            .definitions
            .iter()
            .find_map(|(defined, definition)| (*defined == scope).then_some(definition))
    }

    /// The formula at `(entry, definition)` positions of the table, to bind
    /// it again.
    fn formula_at_position(
        &mut self,
        (entry, definition): (usize, usize),
    ) -> Option<&mut Definition> {
        match self
            .entries_mut()
            .get_mut(entry)?
            .definitions
            .get_mut(definition)?
        {
            (_, DefinedName::Formula(formula)) => Some(&mut **formula),
            (_, DefinedName::Range(_)) => None,
        }
    }

    /// The definition of `key` in exactly `scope`.
    pub(super) fn get(&self, scope: Option<u32>, key: &str) -> Option<&DefinedName> {
        self.defined_at(scope, self.id(key)?)
    }

    /// Define `key` in `scope` as `definition`, replacing the one there.
    pub(super) fn insert(
        &mut self,
        scope: Option<u32>,
        key: String,
        spelling: &str,
        definition: DefinedName,
    ) {
        self.settle();
        let id = self.intern(key, spelling);
        self.settle();
        let Some(entry) = id.and_then(|found| self.entries_mut().get_mut(found.index())) else {
            return;
        };
        if let Some(slot) = entry
            .definitions
            .iter_mut()
            .find(|(defined, _)| *defined == scope)
        {
            slot.1 = definition;
        } else {
            // Most names have one definition.
            entry.definitions.reserve_exact(1);
            entry.definitions.push((scope, definition));
        }
    }

    /// Remove the definition of `key` in `scope`; whether there was one.
    pub(super) fn remove(&mut self, scope: Option<u32>, key: &str) -> bool {
        let Some(id) = self.id(key) else {
            return false;
        };
        let Some(entry) = self.entries_mut().get_mut(id.index()) else {
            return false;
        };
        let before = entry.definitions.len();
        entry.definitions.retain(|(defined, _)| *defined != scope);
        let removed = entry.definitions.len() != before;
        // A name left with no definition frees its list; its entry stays.
        if entry.definitions.is_empty() {
            entry.definitions = Vec::new();
        }
        removed
    }

    pub(super) fn defines(&self, key: &str) -> bool {
        self.id(key)
            .and_then(|id| self.entry(id))
            .is_some_and(|entry| !entry.definitions.is_empty())
    }

    /// Every definition with its scope and its name's spelling, which
    /// [`workbook_name_key`] folds to the name's key.
    pub(super) fn definitions(&self) -> impl Iterator<Item = DefinitionRow<'_>> + '_ {
        self.entries().iter().flat_map(|entry| {
            entry
                .definitions
                .iter()
                .map(move |(scope, definition)| (*scope, &*entry.spelling, definition))
        })
    }

    /// Keep only the definitions `keep` accepts; it gets each one's scope and
    /// its name's spelling, and may change it. Takes a `dyn` closure so each
    /// caller shares one copy of the walk.
    pub(super) fn retain(&mut self, keep: &mut KeepDefinition<'_>) {
        for entry in self.entries_mut() {
            let spelling = &entry.spelling;
            entry
                .definitions
                .retain_mut(|(scope, definition)| keep(*scope, spelling, definition));
        }
    }

    /// The definition a formula on `sheet` reads: the sheet's own, then the
    /// workbook's. Most names have one definition, checked without a loop.
    #[inline]
    fn definition_for(entry: &NameEntry, sheet: u32) -> Option<&DefinedName> {
        if let [(scope, definition)] = entry.definitions.as_slice() {
            return scope.is_none_or(|own| own == sheet).then_some(definition);
        }
        let mut workbook = None;
        for (scope, definition) in &entry.definitions {
            match scope {
                Some(own) if *own == sheet => return Some(definition),
                Some(_) => {}
                None => workbook = Some(definition),
            }
        }
        workbook
    }

    /// Write what a formula writes for a use of `id`: the spelling of the
    /// workbook's definition, else of any definition, else of the first use.
    /// A sheet-qualified use writes its sheet's name from `sheets`, by
    /// handle, first (`'5 Day Roll'!RollLiquids`), and `#REF!` once that
    /// sheet is removed.
    pub(crate) fn write_spelling(&self, id: NameId, sheets: &[String], out: &mut String) {
        let Some(entry) = self.entry(id) else {
            if let Ok(unsettled) = self.unsettled.try_borrow() {
                let index = id.index().saturating_sub(self.entries().len());
                let names = unsettled
                    .as_deref()
                    .map_or(&[][..], |pending| &pending.names);
                if let Some((_, spelling)) = names.get(index) {
                    out.push_str(spelling);
                }
            }
            return;
        };
        if let Some(QualifiedUse { name, sheet }) = entry.qualified() {
            let Some(sheet_name) = sheets.get(sheet as usize) else {
                // No sheet names to write with, or the sheet is removed.
                out.push_str(if sheet == NO_SHEET {
                    "#REF!"
                } else {
                    &entry.spelling
                });
                return;
            };
            write_sheet_name(sheet_name, sheet_name_needs_quotes(sheet_name), out);
            out.push('!');
            self.write_spelling(name, sheets, out);
            return;
        }
        let defined = entry
            .definitions
            .iter()
            .min_by_key(|(scope, _)| scope.is_some())
            .map(|(_, definition)| match definition {
                DefinedName::Range(range) => range.name.as_str(),
                DefinedName::Formula(formula) => formula.name.as_str(),
            });
        out.push_str(defined.unwrap_or(&entry.spelling));
    }

    fn add_memory(&self, metadata: &mut MemoryOwnerStats) {
        let Some(parts) = self.parts.as_deref() else {
            return;
        };
        metadata.add_payload(
            std::mem::size_of::<NameParts>(),
            std::mem::size_of::<NameParts>(),
        );
        metadata.add_hash_table::<Box<str>, NameId>(parts.ids.len(), parts.ids.capacity());
        for key in parts.ids.keys() {
            metadata.add_payload(key.len(), key.len());
        }
        let bytes = parts.entries.capacity() * std::mem::size_of::<NameEntry>();
        metadata.add_payload(
            parts.entries.len() * std::mem::size_of::<NameEntry>(),
            bytes,
        );
        for entry in &parts.entries {
            metadata.add_payload(entry.spelling.len(), entry.spelling.len());
            let bytes =
                entry.definitions.capacity() * std::mem::size_of::<(Option<u32>, DefinedName)>();
            metadata.add_payload(bytes, bytes);
            for (_, definition) in &entry.definitions {
                match definition {
                    DefinedName::Range(range) => {
                        metadata.add_payload(range.name.len(), range.name.capacity());
                    }
                    DefinedName::Formula(formula) => {
                        let bytes = std::mem::size_of::<Definition>();
                        metadata.add_payload(bytes, bytes);
                        metadata.add_payload(formula.name.len(), formula.name.capacity());
                        metadata.add_payload(formula.source.len(), formula.source.capacity());
                        formula.ast.heap_memory_stats(metadata);
                        formula.expression.heap_memory_stats(metadata);
                    }
                }
            }
        }
    }
}

impl Definition {
    /// Whether a cell at `(row, col)` reads the formula in place: moved by
    /// that row and column, every relative reference stays in the sheet.
    #[inline]
    const fn fits_at(&self, (row, col): (u32, u32)) -> bool {
        row.saturating_add(self.reach.0) <= SHEET_ROWS
            && col.saturating_add(self.reach.1) <= SHEET_COLS
    }

    /// `expression` placed for the cell at (`row`, `col`) on `sheet`: its
    /// relative references moved there and its table references bound.
    fn placed(&self, sheet: u32, row: u32, col: u32, tables: &TableSlots) -> Box<Ast> {
        let mut tree = Box::new(self.expression.clone());
        translate_name_refs(&mut tree, row, col);
        resolve_structured_refs(
            &mut tree,
            sheet,
            row,
            col,
            &|reference, at, at_row, at_col| {
                tables.bind(
                    reference.written(),
                    AbsCellKey {
                        sheet: at,
                        row: at_row,
                        col: at_col,
                    },
                )
            },
        );
        tree
    }

    /// Rewrite the tree with `rewrite`; the source follows a changed tree in
    /// the references it writes differently. A definition's table
    /// references stay unbound, so only sheet names are needed.
    fn rewrite(&mut self, sheets: &[String], rewrite: impl FnOnce(&mut Ast) -> bool) -> bool {
        if !rewrite(&mut self.ast) {
            return false;
        }
        let names = WrittenNames {
            sheets,
            tables: None,
            names: None,
        };
        self.source = write_references(&self.source, &self.ast, &names);
        true
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Define `name` in `scope` (a sheet handle, or -1 for the workbook) as
    /// `source`, a formula with its leading `=` whose relative references
    /// are relative to A1. It replaces a range or formula of the same name
    /// and scope. Rejects a name that is not formula-safe or that a table
    /// has, a removed scope sheet, and a formula that does not parse or
    /// names a missing sheet.
    #[wasm_bindgen(js_name = setNamedFormula)]
    pub fn set_named_formula(&mut self, name: &str, scope: i32, source: &str) -> bool {
        let Ok(name_scope) = self.defined_name_scope(name, scope) else {
            return false;
        };
        let Some(ast) = parse_name(source)
            .ok()
            .and_then(|ast| self.resolve_sheets(ast).ok())
        else {
            return false;
        };

        let key = workbook_name_key(name);
        let definition = Definition {
            name: name.to_owned(),
            source: source.to_owned(),
            positional: is_positional(&ast),
            ast,
            expression: Ast::Missing,
            nodes: Cell::new(None),
            follows_names: true,
            plain: false,
            reach: NEVER_IN_PLACE,
            sheet_shapes: None,
            facts: NameFacts::default(),
        };
        self.bindings.names.insert(
            name_scope,
            key.clone(),
            name,
            DefinedName::Formula(Box::new(definition)),
        );
        self.rebind_name_users(vec![key]);
        self.recompute_all_sheets();
        true
    }

    /// The formula of the defined name `name` in `scope` (-1 for the
    /// workbook), or nothing when the name holds no formula there. A sheet
    /// rename, a sheet removal or a row or column edit can rewrite it.
    #[wasm_bindgen(js_name = namedFormulaSource)]
    pub fn named_formula_source(&self, name: &str, scope: i32) -> Option<String> {
        let name_scope = u32::try_from(scope).ok();
        match self
            .bindings
            .names
            .get(name_scope, &workbook_name_key(name))?
        {
            DefinedName::Formula(definition) => Some(definition.source.clone()),
            DefinedName::Range(_) => None,
        }
    }
}

impl CellStore {
    /// Bind the defined names of a formula on `formula_sheet`: each name
    /// becomes its table id, and a call of a name that holds a formula
    /// becomes a call of that formula's value. LET and LAMBDA names stay.
    /// Each use's shape is left clear for [`shapes::mark`].
    pub(super) fn bind_formula_names(&self, ast: Ast, formula_sheet: u32) -> Ast {
        let table = &self.bindings.names;
        bind_defined_names(ast, &mut |name, call| {
            if !call {
                if let Some(id) = self.sheet_qualified_name(name) {
                    return Some(Ast::DefinedName(id, false));
                }
            }
            let key = workbook_name_key(name);
            if call {
                let id = table.id(&key)?;
                return table
                    .holds_formula(id, formula_sheet)
                    .then_some(Ast::DefinedName(id, false));
            }
            table
                .intern(key, name)
                .map(|id| Ast::DefinedName(id, false))
        })
    }

    /// The id of `text` when it is a name qualified by a live sheet of this
    /// workbook, as `Sheet2!Rate` or `'5 Day Roll'!RollLiquids` (the parser
    /// keeps the quotes); `None` for any other text, such as a name of a
    /// linked workbook.
    fn sheet_qualified_name(&self, text: &str) -> Option<NameId> {
        let (qualifier, name) = text.rsplit_once('!')?;
        let sheet_name = unquoted_sheet_name(qualifier);
        // A sheet of a linked workbook (`[Budget.xlsx]Annual`) is the link's.
        if is_external_sheet(&sheet_name) {
            return None;
        }
        let sheet = self.sheet_handle(&sheet_name)?;
        if self.sheet_alive.get(sheet as usize) != Some(&true) {
            return None;
        }
        self.bindings
            .names
            .intern_qualified(sheet, workbook_name_key(name), name, text)
    }

    /// The defined names of a formula on `sheet`, for its walks and its
    /// evaluation.
    pub(crate) const fn name_scope(&self, sheet: usize) -> NameScope<'_> {
        NameScope::new(&self.bindings, sheet as u32)
    }

    /// Add to `changed` the names whose formula has a table reference: a
    /// table edit changes how the formulas that use them read.
    pub(super) fn add_names_over_tables(&self, changed: &mut Vec<String>) {
        for (_, spelling, definition) in self.bindings.names.definitions() {
            let DefinedName::Formula(formula) = definition else {
                continue;
            };
            let mut uses_table = false;
            for_each_table_ref(&formula.ast, &mut |_| uses_table = true);
            if uses_table {
                changed.push(workbook_name_key(spelling));
            }
        }
    }

    /// Add to `changed` every name whose formula uses a name in it, directly
    /// or through other names.
    fn add_names_using(&self, changed: &mut Vec<String>) {
        let table = &self.bindings.names;
        loop {
            let before = changed.len();
            for (_, spelling, definition) in table.definitions() {
                let DefinedName::Formula(formula) = definition else {
                    continue;
                };
                let key = workbook_name_key(spelling);
                if changed.contains(&key) {
                    continue;
                }
                let mut uses = NameUses::default();
                used_names(&formula.ast, &mut uses);
                if uses
                    .names
                    .iter()
                    .any(|name| changed.contains(&workbook_name_key(name)))
                {
                    changed.push(key);
                }
            }
            if changed.len() == before {
                return;
            }
        }
    }

    /// After the names in `changed` (folded names) changed, give the
    /// formulas that use one, or a name whose formula uses one, their reads
    /// and flags again from their trees, which hold only the names' ids; the
    /// dependency index patches their reads and they recalculate. A formula
    /// whose tree a change does alter is parsed again from its text: one
    /// that calls a changed name or holds one unbound, and one that reads a
    /// changed name and has a LET, whose tree is resolved in place.
    pub(super) fn rebind_name_users(&mut self, mut changed: Vec<String>) {
        if changed.is_empty() {
            return;
        }
        self.bind_name_definitions();
        self.add_names_using(&mut changed);
        let table = self.bindings.names.settled();
        let mut ids: Vec<NameId> = changed.iter().filter_map(|key| table.id(key)).collect();
        // A sheet-qualified use reads its name, so it changes with it.
        let qualified = table.qualified_uses_of(&ids);
        ids.extend(qualified);
        let mut users = Vec::new();
        for (sheet, data) in self.sheets.iter().enumerate() {
            if self.sheet_alive.get(sheet) != Some(&true) {
                continue;
            }
            for formula in name_users_family(&data.formulas, &self.formula_slots) {
                let Some(ast) = self
                    .formula_slots
                    .get(formula)
                    .and_then(|entry| entry.ast.as_ref())
                else {
                    continue;
                };
                let callable = |id: NameId| self.bindings.names.holds_formula(id, sheet as u32);
                match name_use(ast, &ids, &changed, &callable) {
                    NameUse::None => {}
                    NameUse::Read => users.push((formula, false)),
                    NameUse::Bound => users.push((formula, true)),
                }
            }
        }
        for (formula, parse_again) in users {
            let Some(at) = self.formula_slots.location(formula) else {
                continue;
            };
            let replacement = if parse_again {
                let Some(source) = self
                    .formula_slots
                    .get(formula)
                    .map(|entry| entry.source(&self.written_names()).into_owned())
                else {
                    continue;
                };
                Some(self.parse_formula_entry(&source, at.sheet, at.row, at.col))
            } else {
                let names = NameScope::new(&self.bindings, at.sheet);
                self.formula_slots.get_mut(formula).and_then(|entry| {
                    crate::eval::with_formula_origin((at.row, at.col), || entry.rebound(names))
                })
            };
            if let Some(entry) = replacement {
                self.replace_bound_formula(at, entry);
            }
        }
    }

    /// Bind every name definition's formula again: its names to their ids
    /// and its calls to the names that hold a formula now. A formula whose
    /// reads would pass [`EXPANSION_NODE_LIMIT`] nodes, counting each name
    /// it uses at that name's size, becomes `#NUM!`. Then the shapes of the
    /// names in each formula are marked ([`Self::mark_definition_shapes`]).
    pub(super) fn bind_name_definitions(&mut self) {
        let table = self.bindings.names.settled();
        let mut written = Vec::new();
        for (entry_index, entry) in table.entries().iter().enumerate() {
            for (definition_index, (scope, definition)) in entry.definitions.iter().enumerate() {
                if let DefinedName::Formula(formula) = definition {
                    let sheet = scope.unwrap_or(NO_SHEET);
                    written.push(((entry_index, definition_index), sheet, formula.ast.clone()));
                }
            }
        }
        let mut bound = Vec::with_capacity(written.len());
        for (at, sheet, ast) in written {
            #[cfg_attr(
                not(feature = "analysis"),
                allow(
                    unused_mut,
                    reason = "only the analysis build numbers LAMBDA parameters in place"
                )
            )]
            let mut expression = self.bind_formula_names(ast, sheet);
            // A named LAMBDA reads its parameters from the call frame, like
            // one written in a formula.
            #[cfg(feature = "analysis")]
            crate::eval::analysis::lambda::resolve_parameters(&mut expression);
            bound.push((at, expression));
        }
        let table = &mut self.bindings.names;
        for (at, expression) in &mut bound {
            if let Some(formula) = table.formula_at_position(*at) {
                formula.expression = std::mem::replace(expression, Ast::Missing);
                let mut reads_tables = false;
                for_each_table_ref(&formula.expression, &mut |_| reads_tables = true);
                formula.follows_names = follows_names(&formula.expression);
                formula.plain = !formula.follows_names
                    && reference_target(&formula.expression, NO_SHEET, (0, 0)).is_none();
                formula.reach = if reads_tables || holds_lambda(&formula.expression) {
                    NEVER_IN_PLACE
                } else {
                    relative_reach(&formula.expression)
                };
                formula.nodes.set(None);
            }
        }
        for (at, _) in bound {
            let oversized = table.entries().get(at.0).is_some_and(|entry| {
                let scope = entry.definitions.get(at.1).and_then(|(scope, _)| *scope);
                NameId::at(at.0)
                    .is_some_and(|id| definition_size(table, (scope, id), 0) > EXPANSION_NODE_LIMIT)
            });
            if let Some(formula) = oversized.then(|| table.formula_at_position(at)).flatten() {
                formula.expression = Ast::Array(Box::new(ArrayLiteral {
                    cols: 1,
                    values: Rc::from([Value::Error(FormulaError::Num)]),
                }));
            }
        }
        self.mark_definition_shapes();
    }

    /// Follow a row (or, with `columns`, column) insertion or deletion on
    /// `edited_sheet` in every name's formula. Adds to `changed` the names
    /// that read differently: a name whose formula changed, and a name
    /// placed by the cell that reads it, since formulas moved.
    pub(super) fn shift_named_formulas(
        &mut self,
        edited_sheet: u32,
        (at, delta): (u32, i64),
        columns: bool,
        changed: &mut Vec<String>,
    ) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            let mut moved = false;
            for (_, definition) in &mut entry.definitions {
                let DefinedName::Formula(formula) = definition else {
                    continue;
                };
                let shifted = formula.rewrite(sheets, |ast| {
                    if columns {
                        shift_cols(ast, at, delta, NO_SHEET, edited_sheet)
                    } else {
                        shift_rows(ast, at, delta, NO_SHEET, edited_sheet)
                    }
                });
                moved |= formula.positional || shifted;
            }
            if moved {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow `count` rows (or, with `columns`, columns) of `edited_sheet`
    /// moved from `from` to `to` in every name: a named range's span and the
    /// references of a name's formula. Adds to `changed` the names that read
    /// differently.
    pub(super) fn move_named_references(
        &mut self,
        edited_sheet: u32,
        columns: bool,
        (from, count, to): (u32, u32, u32),
        changed: &mut Vec<String>,
    ) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            let mut moved = false;
            for (_, definition) in &mut entry.definitions {
                moved |= match definition {
                    DefinedName::Formula(formula) => {
                        formula.positional
                            | formula.rewrite(sheets, |ast| {
                                move_refs(ast, edited_sheet, NO_SHEET, columns, (from, count, to))
                            })
                    }
                    DefinedName::Range(range) if range.sheet == edited_sheet => {
                        let (start, end) = if columns {
                            (&mut range.col_start, &mut range.col_end)
                        } else {
                            (&mut range.row_start, &mut range.row_end)
                        };
                        let moved = moved_span(*start, *end, from, count, to);
                        let differs = moved.is_some_and(|span| span != (*start, *end));
                        if let Some(span) = moved {
                            (*start, *end) = span;
                        }
                        differs
                    }
                    DefinedName::Range(_) => false,
                };
            }
            if moved {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow a block of cells that moves in every name: a name's formula
    /// as a cell's formula follows it, and a named range as a range in a
    /// formula does.
    pub(super) fn move_named_cells(&mut self, edit: &CellMove, changed: &mut Vec<String>) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            let mut moved = false;
            for (_, definition) in &mut entry.definitions {
                moved |= match definition {
                    DefinedName::Formula(formula) => {
                        formula.positional
                            | formula.rewrite(sheets, |ast| move_cell_refs(ast, NO_SHEET, edit))
                    }
                    DefinedName::Range(range) => {
                        let moved = edit.moved_range(
                            range.sheet,
                            (range.row_start, range.col_start),
                            (range.row_end, range.col_end),
                        );
                        if let Some([sheet, r0, c0, r1, c1]) = moved {
                            range.sheet = sheet;
                            (range.row_start, range.col_start) = (r0, c0);
                            (range.row_end, range.col_end) = (r1, c1);
                        }
                        moved.is_some()
                    }
                };
            }
            if moved {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    /// Follow the rename of the sheet `handle` from `old_name` to `name` in
    /// every named formula: its references, and the names it qualifies by
    /// that sheet (`Sheet2!Rate`), which a definition keeps unbound.
    pub(super) fn rename_sheet_in_named_formulas(
        &mut self,
        handle: u32,
        old_name: &str,
        name: &str,
    ) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            for (_, definition) in &mut entry.definitions {
                if let DefinedName::Formula(formula) = definition {
                    formula.rewrite(sheets, |ast| {
                        rename_sheet_refs(ast, handle, name)
                            | rename_qualified_names(ast, old_name, name)
                    });
                }
            }
        }
    }

    /// Turn a removed sheet's references into `#REF!`, adding the names
    /// whose formula changed to `changed`. The definitions scoped to that
    /// sheet are already removed.
    pub(super) fn remove_sheet_from_named_formulas(
        &mut self,
        handle: u32,
        changed: &mut Vec<String>,
    ) {
        let sheets = &self.sheet_names;
        for entry in self.bindings.names.entries_mut() {
            let mut invalidated = false;
            for (_, definition) in &mut entry.definitions {
                if let DefinedName::Formula(formula) = definition {
                    invalidated |=
                        formula.rewrite(sheets, |ast| invalidate_sheet_refs(ast, handle));
                }
            }
            if invalidated {
                changed.push(workbook_name_key(&entry.spelling));
            }
        }
    }

    pub(super) fn add_defined_name_memory(&self, metadata: &mut MemoryOwnerStats) {
        self.bindings.names.add_memory(metadata);
    }

    /// Every named formula's scope, name and formula, for a same-build
    /// transfer.
    pub(super) fn named_formula_sources(&self) -> impl Iterator<Item = FormulaSource<'_>> + '_ {
        self.bindings
            .names
            .definitions()
            .filter_map(|(scope, _, definition)| match definition {
                DefinedName::Formula(formula) => {
                    Some((scope, formula.name.as_str(), formula.source.as_str()))
                }
                DefinedName::Range(_) => None,
            })
    }

    /// Define a transferred name without binding formulas, which the
    /// transfer has not read yet.
    #[cfg(any(target_arch = "wasm32", test))]
    pub(super) fn insert_transferred_named_formula(
        &mut self,
        scope: Option<u32>,
        name: String,
        source: String,
    ) -> Result<(), String> {
        let ast = parse_name(&source)
            .ok()
            .and_then(|ast| self.resolve_sheets(ast).ok())
            .ok_or("invalid transferred defined name")?;
        let key = workbook_name_key(&name);
        let definition = Definition {
            positional: is_positional(&ast),
            name: name.clone(),
            source,
            ast,
            expression: Ast::Missing,
            nodes: Cell::new(None),
            follows_names: true,
            plain: false,
            reach: NEVER_IN_PLACE,
            sheet_shapes: None,
            facts: NameFacts::default(),
        };
        self.bindings.names.insert(
            scope,
            key,
            &name,
            DefinedName::Formula(Box::new(definition)),
        );
        Ok(())
    }
}

/// The nodes a read of the definition `(scope, id)` walks, counting each name
/// in it at its own size, saturating, and kept in the definition. A name
/// met again inside its own formula counts as one node, as it reads as
/// undefined.
fn definition_size(table: &NameTable, (scope, id): (Option<u32>, NameId), depth: usize) -> usize {
    let Some(DefinedName::Formula(formula)) = table.defined_at(scope, id) else {
        return 1;
    };
    if let Some(size) = formula.nodes.get() {
        return size;
    }
    // A cycle reads as undefined where it closes.
    formula.nodes.set(Some(1));
    let size = if depth > FORMULA_RECURSION_LIMIT {
        usize::MAX
    } else {
        expression_size(table, &formula.expression, scope, depth)
    };
    formula.nodes.set(Some(size));
    size
}

/// The nodes of `ast`, counting each name in it at the size of its
/// definition in `scope`, else the workbook's.
fn expression_size(table: &NameTable, ast: &Ast, scope: Option<u32>, depth: usize) -> usize {
    if let Ast::DefinedName(id, _) = ast {
        let own = scope.filter(|_| table.defined_at(scope, *id).is_some());
        return definition_size(table, (own, *id), depth + 1);
    }
    let mut size: usize = 1;
    #[cfg(feature = "analysis")]
    if let Ast::Lambda(definition) = ast {
        size = size.saturating_add(definition.parameters.len());
    }
    ast.any_child(&mut |child| {
        size = size.saturating_add(expression_size(table, child, scope, depth));
        false
    });
    size
}

/// How a formula uses the changed names.
enum NameUse {
    None,
    /// It reads a changed name through its id: its reads and flags change.
    Read,
    /// Its tree binds differently: it calls a changed name or holds one
    /// unbound; or it reads one and has a LET, whose tree is resolved in
    /// place.
    Bound,
}

/// The formulas of a sheet whose tree uses a defined name. A name change
/// scans every formula for them and usually finds few, so the scan has a
/// loop of its own, out of line; the `_family` suffix keeps wasm-opt from
/// inlining it back. Under JavaScriptCore, a list makes the scan of the
/// `name-define-unused` benchmark about 7% faster than a callback per user.
#[inline(never)]
fn name_users_family(formulas: &SheetFormulas, slots: &FormulaStore) -> Vec<FormulaId> {
    formulas
        .ids()
        .filter(|&formula| slots.get(formula).is_some_and(FormulaEntry::uses_names))
        .collect()
}

/// How `ast` uses the names `ids` (or the folded names `keys`, for names it
/// holds unbound).
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node is walked through its children"
)]
fn name_use(
    ast: &Ast,
    ids: &[NameId],
    keys: &[String],
    callable: &dyn Fn(NameId) -> bool,
) -> NameUse {
    let mut reads = false;
    let mut binds = false;
    let mut has_let = false;
    let mut visit = |node: &Ast| match node {
        Ast::DefinedName(id, _) => reads |= ids.contains(id),
        Ast::Name(name) => binds |= keys.contains(&workbook_name_key(name)),
        Ast::UnknownFunc(call) => {
            binds |= keys.contains(&workbook_name_key(&call.name))
                || matches!(call.args.first(), Some(Ast::DefinedName(id, _))
                    if ids.contains(id) && !callable(*id));
        }
        Ast::Func(crate::calc::Func::Let, ..) => has_let = true,
        _ => {}
    };
    walk(ast, &mut visit);
    if binds || (reads && has_let) {
        NameUse::Bound
    } else if reads {
        NameUse::Read
    } else {
        NameUse::None
    }
}

fn walk(ast: &Ast, visit: &mut AstVisit<'_>) {
    visit(ast);
    ast.any_child(&mut |child| {
        walk(child, visit);
        false
    });
}

/// Whether `ast` uses a defined name or calls a function that may be one.
fn follows_names(ast: &Ast) -> bool {
    matches!(ast, Ast::DefinedName(..) | Ast::UnknownFunc(_))
        || ast.any_child(&mut |child| follows_names(child))
}

/// Whether `ast` holds a LAMBDA, whose body runs where it is called.
#[cfg(feature = "analysis")]
fn holds_lambda(ast: &Ast) -> bool {
    matches!(ast, Ast::Lambda(_)) || ast.any_child(&mut |child| holds_lambda(child))
}

/// Whether `ast` holds a LAMBDA; only the analysis build has them.
#[cfg(not(feature = "analysis"))]
const fn holds_lambda(_: &Ast) -> bool {
    false
}

/// A name's formula that is one cell or range reference, read as a range
/// on `formula_sheet` with its relative axes moved by `shift`: an
/// unqualified reference reads that sheet. The caller keeps every moved
/// axis in the sheet.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node is not a single cell or range"
)]
fn reference_target(ast: &Ast, formula_sheet: u32, shift: (u32, u32)) -> Option<CellRange> {
    let cell = |sheet: u32, row: u32, col: u32, flags: RefFlags| {
        let (placed_row, placed_col) = shifted_cell(shift, row, col, flags);
        CellRange::new(sheet, placed_row, placed_col, placed_row, placed_col)
    };
    Some(match ast {
        Ast::Cell(row, col, flags) => cell(formula_sheet, *row, *col, *flags),
        Ast::AbsCell(sheet, row, col, flags) => cell(sheet.handle, *row, *col, *flags),
        Ast::Range(r0, c0, r1, c1, flags) => {
            shifted_range(shift, formula_sheet, (*r0, *c0), (*r1, *c1), *flags)
        }
        Ast::AbsRange(sheet, r0, c0, r1, c1, flags) => {
            shifted_range(shift, sheet.handle, (*r0, *c0), (*r1, *c1), *flags)
        }
        _ => return None,
    })
}

/// What [`used_names`] gathers: the names a formula uses, and the LET
/// variables in scope at the node it walks.
#[derive(Default)]
struct NameUses<'a> {
    names: Vec<&'a str>,
    locals: Vec<&'a str>,
}

impl<'a> NameUses<'a> {
    /// Adds `name` unless a LET variable in scope has its spelling: inside
    /// its LET, a variable reads its own value whatever defined name is
    /// spelled the same, as in Excel.
    fn add(&mut self, name: &'a str) {
        if !self
            .locals
            .iter()
            .any(|local| local.eq_ignore_ascii_case(name))
        {
            self.names.push(name);
        }
    }
}

/// Adds to `uses` the names that `ast` uses, as a name or as a function it
/// calls. A name's formula keeps its LET variables as names, so a LET's
/// variables are in scope from the value after each one to the end of the
/// LET, as the binder scopes them.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node uses no name"
)]
fn used_names<'a>(ast: &'a Ast, uses: &mut NameUses<'a>) {
    match ast {
        Ast::Name(name) => uses.add(name),
        Ast::UnknownFunc(call) => {
            uses.add(&call.name);
            for arg in &call.args {
                used_names(arg, uses);
            }
        }
        Ast::Func(crate::calc::Func::Let, args, _) if args.len() >= 3 && args.len() % 2 == 1 => {
            let outer = uses.locals.len();
            if let Some((body, bindings)) = args.split_last() {
                for [binding, value] in bindings.as_chunks::<2>().0 {
                    used_names(value, uses);
                    if let Ast::Name(local) = binding {
                        uses.locals.push(local);
                    }
                }
                used_names(body, uses);
            }
            uses.locals.truncate(outer);
        }
        Ast::Func(_, args, _) => {
            for arg in args {
                used_names(arg, uses);
            }
        }
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            used_names(left, uses);
            used_names(right, uses);
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => used_names(inner, uses),
        Ast::LetSlot { expression, .. } => used_names(expression, uses),
        #[cfg(feature = "analysis")]
        Ast::Lambda(definition) => used_names(&definition.body, uses),
        _ => {}
    }
}

/// Whether a name's formula reads differently from different cells: it has
/// a relative row or column, or a table reference, which can name the row
/// of the cell that uses it.
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "Ast has variants that exist only with the analysis feature, so a full list differs between builds; every other node has no reference to read"
)]
fn is_positional(ast: &Ast) -> bool {
    match ast {
        Ast::Cell(_, _, flags) | Ast::AbsCell(_, _, _, flags) => {
            !flags.row_abs() || !flags.col_abs()
        }
        Ast::Range(.., flags) | Ast::AbsRange(.., flags) => [flags.start, flags.end]
            .iter()
            .any(|corner| !corner.row_abs() || !corner.col_abs()),
        Ast::SheetCell(reference) => !reference.flags.row_abs() || !reference.flags.col_abs(),
        Ast::SheetRange(reference) => [reference.flags.start, reference.flags.end]
            .iter()
            .any(|corner| !corner.row_abs() || !corner.col_abs()),
        Ast::SheetSpan(span) => [span.flags.start, span.flags.end]
            .iter()
            .any(|corner| !corner.row_abs() || !corner.col_abs()),
        Ast::UnresolvedStructured(_) | Ast::Structured(_) => true,
        Ast::Func(_, args, _) => args.iter().any(is_positional),
        Ast::UnknownFunc(call) => call.args.iter().any(is_positional),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => {
            is_positional(left) || is_positional(right)
        }
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => is_positional(inner),
        Ast::LetSlot { expression, .. } => is_positional(expression),
        #[cfg(feature = "analysis")]
        Ast::Lambda(definition) => is_positional(&definition.body),
        _ => false,
    }
}

#[wasm_bindgen]
impl CellStore {
    /// Define `name` in `scope` (a sheet handle, or -1 for the workbook) as
    /// the cells `row_start..=row_end`, `col_start..=col_end` of `sheet`.
    /// It replaces a range or formula of the same name and scope, and the
    /// formulas that use the name are bound again. Rejects a name that is
    /// not formula-safe or that a table has, a removed sheet, and a range
    /// outside the sheet.
    #[wasm_bindgen(js_name = setNamedRange)]
    #[expect(
        clippy::too_many_arguments,
        reason = "wasm-bindgen export: JS passes flat scalars and typed arrays"
    )]
    pub fn set_named_range(
        &mut self,
        name: &str,
        scope: i32,
        sheet: usize,
        row_start: usize,
        col_start: usize,
        row_end: usize,
        col_end: usize,
    ) -> bool {
        let Ok(name_scope) = self.defined_name_scope(name, scope) else {
            return false;
        };
        if self.sheet_alive.get(sheet) != Some(&true)
            || row_start > row_end
            || col_start > col_end
            || row_end >= self.sheets[sheet].cells.row_count()
            || col_end >= self.sheets[sheet].cells.n_cols()
        {
            return false;
        }
        let key = workbook_name_key(name);
        let definition = NamedRangeRef {
            name: name.to_owned(),
            scope: name_scope,
            sheet: sheet as u32,
            row_start: row_start as u32,
            col_start: col_start as u32,
            row_end: row_end as u32,
            col_end: col_end as u32,
        };
        let changed = vec![key.clone()];
        self.bindings
            .names
            .insert(name_scope, key, name, DefinedName::Range(definition));
        self.rebind_name_users(changed);
        self.recompute_all_sheets();
        true
    }

    /// Remove the defined name `name` in `scope` (-1 for the workbook),
    /// whether it refers to a range or holds a formula.
    #[wasm_bindgen(js_name = removeNamedRange)]
    pub fn remove_named_range(&mut self, name: &str, scope: i32) -> bool {
        let key = workbook_name_key(name);
        if !self
            .bindings
            .names
            .settled()
            .remove(u32::try_from(scope).ok(), &key)
        {
            return false;
        }
        self.rebind_name_users(vec![key]);
        self.recompute_all_sheets();
        true
    }
}

/// A new defined name the workbook cannot take: it is not formula-safe, a
/// table has it, or its sheet is gone.
struct UnusableName;

impl CellStore {
    /// The scope of a new defined name `name`: `None` for the workbook (a
    /// negative `scope`), else the live sheet handle.
    fn defined_name_scope(&self, name: &str, scope: i32) -> Result<Option<u32>, UnusableName> {
        if name.is_empty()
            || !matches!(parse(name), Ok(Ast::Name(_)))
            || self.bindings.tables.named(name).is_some()
        {
            return Err(UnusableName);
        }
        let Ok(sheet_scope) = u32::try_from(scope) else {
            return Ok(None);
        };
        if self
            .sheet_alive
            .get(sheet_scope as usize)
            .copied()
            .unwrap_or_default()
        {
            Ok(Some(sheet_scope))
        } else {
            Err(UnusableName)
        }
    }

    /// Follow a row (or, with `columns`, column) insertion or deletion of
    /// `delta` at `at` on `edited_sheet` in every named range, adding the
    /// names it moved or removed to `changed`. A range the edit deletes
    /// whole is removed.
    pub(super) fn rebase_named_ranges(
        &mut self,
        edited_sheet: u32,
        (at, delta): (u32, i64),
        columns: bool,
        changed: &mut Vec<String>,
    ) {
        self.bindings
            .names
            .settled()
            .retain(&mut |_, spelling, definition| {
                let DefinedName::Range(range) = definition else {
                    return true;
                };
                if range.sheet != edited_sheet {
                    return true;
                }
                let (start, end) = if columns {
                    (&mut range.col_start, &mut range.col_end)
                } else {
                    (&mut range.row_start, &mut range.row_end)
                };
                let shifted = shift_range(*start, *end, at, delta);
                if shifted == Some((*start, *end)) {
                    return true;
                }
                changed.push(workbook_name_key(spelling));
                let Some(span) = shifted else {
                    return false;
                };
                (*start, *end) = span;
                true
            });
    }
}

/// The sheet name a qualifier writes, without its quotes: `'5 Day Roll'`
/// is `5 Day Roll`, and `'Bob''s'` is `Bob's`.
fn unquoted_sheet_name(qualifier: &str) -> Cow<'_, str> {
    qualifier
        .strip_prefix('\'')
        .and_then(|inner| inner.strip_suffix('\''))
        .map_or(Cow::Borrowed(qualifier), |inner| {
            Cow::Owned(inner.replace("''", "'"))
        })
}

/// Write the names in `ast` qualified by the sheet `old_name` with the
/// sheet's new `name`; whether any changed.
fn rename_qualified_names(ast: &mut Ast, old_name: &str, name: &str) -> bool {
    if let Ast::Name(text) = ast {
        let Some((qualifier, local)) = text.rsplit_once('!') else {
            return false;
        };
        if sheet_name_key(&unquoted_sheet_name(qualifier)) != sheet_name_key(old_name) {
            return false;
        }
        let mut renamed = String::new();
        write_sheet_name(name, sheet_name_needs_quotes(name), &mut renamed);
        renamed.push('!');
        renamed.push_str(local);
        *text = renamed.into_boxed_str();
        return true;
    }
    ast.fold_children_mut(&mut |child| rename_qualified_names(child, old_name, name))
}
