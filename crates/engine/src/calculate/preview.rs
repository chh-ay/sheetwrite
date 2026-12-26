//! The result of a formula text, evaluated against the store without changing it. Every referenced
//! formula is read from its stored result, and nothing registers a dependency, writes a cell or a
//! spill, or creates history. A walk over the tree first refuses functions that change state (RAND,
//! RANDBETWEEN, RANDARRAY) and host functions; the limits of `preview_limits` keep a preview within
//! its time budget.

use sheetwrite_document::cells::Formula;
use sheetwrite_document::record::is_within;

use crate::calculate::formula_slots::FormulaResults;
use crate::calculate::formula_slots::FormulaWork;
use crate::convert::{u32_from_usize, usize_from_u32};
use crate::formula::Ast;
use crate::formula::NameUse;
use crate::sheet::cells::encode_num;
use crate::sheet::cells::encode_str_id;
use crate::sheet::sheet_handle::SheetHandle;
use crate::store::names::shapes;
use crate::store::CellStore;
use crate::value::types::FormulaError;
use crate::value::types::Value;
use crate::value::types::KIND_BOOL;
use crate::value::types::KIND_EMPTY;
use crate::value::types::KIND_NUMBER;
use crate::value::types::KIND_STRING;

use super::place::FormulaOriginGuard;
use super::preview_limits::PreviewScope;
use super::{ast_produces_array, EvalPass};

const PREVIEW_NESTING: usize = 256;
const PREVIEW_FIELDS: usize = 5;

/// What a preview returned. JavaScript reads the status as its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FormulaPreviewStatus {
    Value = 0,
    /// An array: `rows` × `columns`, with its top-left value.
    Array = 1,
    /// The formula calls a function that changes state or a host function.
    UnsafeFunction = 2,
    CostLimit = 3,
    Loading = 4,
    Syntax = 5,
}

/// The kind of a preview's value. JavaScript reads the kind as its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FormulaPreviewKind {
    Blank = 0,
    Number = 1,
    Text = 2,
    /// A logical value: `number` is 1 or 0.
    Boolean = 3,
    /// An error: `text` is its text, such as `#N/A`.
    Error = 4,
}

#[derive(Debug)]
pub(crate) struct FormulaPreview {
    status: FormulaPreviewStatus,
    kind: FormulaPreviewKind,
    number: f64,
    text: Option<String>,
    rows: u32,
    columns: u32,
}

#[cfg(test)]
impl FormulaPreview {
    pub(crate) const fn status(&self) -> FormulaPreviewStatus {
        self.status
    }

    pub(crate) const fn kind(&self) -> FormulaPreviewKind {
        self.kind
    }

    pub(crate) const fn number(&self) -> f64 {
        self.number
    }

    pub(crate) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub(crate) const fn rows(&self) -> u32 {
        self.rows
    }

    pub(crate) const fn columns(&self) -> u32 {
        self.columns
    }
}

impl FormulaPreview {
    fn fields(&self) -> [f64; PREVIEW_FIELDS] {
        let status = match self.status {
            FormulaPreviewStatus::Value => 0.0,
            FormulaPreviewStatus::Array => 1.0,
            FormulaPreviewStatus::UnsafeFunction => 2.0,
            FormulaPreviewStatus::CostLimit => 3.0,
            FormulaPreviewStatus::Loading => 4.0,
            FormulaPreviewStatus::Syntax => 5.0,
        };
        let kind = match self.kind {
            FormulaPreviewKind::Blank => 0.0,
            FormulaPreviewKind::Number => 1.0,
            FormulaPreviewKind::Text => 2.0,
            FormulaPreviewKind::Boolean => 3.0,
            FormulaPreviewKind::Error => 4.0,
        };
        [
            status,
            kind,
            self.number,
            f64::from(self.rows),
            f64::from(self.columns),
        ]
    }
}

impl FormulaPreview {
    const fn unavailable(status: FormulaPreviewStatus) -> Self {
        Self {
            status,
            kind: FormulaPreviewKind::Blank,
            number: 0.0,
            text: None,
            rows: 0,
            columns: 0,
        }
    }

    fn value(status: FormulaPreviewStatus, value: Value, (rows, columns): (usize, usize)) -> Self {
        let (kind, number, text) = match value {
            Value::Blank => (FormulaPreviewKind::Blank, 0.0, None),
            Value::Number(number) => (FormulaPreviewKind::Number, number, None),
            Value::Bool(flag) => (FormulaPreviewKind::Boolean, f64::from(u8::from(flag)), None),
            Value::Text(text) => (FormulaPreviewKind::Text, 0.0, Some(text.to_string())),
            Value::Error(error) => (
                FormulaPreviewKind::Error,
                0.0,
                Some(error.shown_text().to_owned()),
            ),
        };
        Self {
            status,
            kind,
            number,
            text,
            rows: u32_from_usize(rows),
            columns: u32_from_usize(columns),
        }
    }
}

impl CellStore {
    #[must_use]
    pub fn preview_formula_fields(
        &self,
        cell: &[u32],
        source: &str,
        out: &mut [f64],
    ) -> Option<String> {
        let &[sheet, row, column] = cell else {
            return None;
        };
        let preview = self.preview_formula(SheetHandle::from_raw(sheet), row, column, source);
        for (slot, field) in out.iter_mut().zip(preview.fields()) {
            *slot = field;
        }
        preview.text
    }

    #[must_use]
    pub fn calc_error_sub_type(&self, cell: &[u32], source: &str) -> u8 {
        let &[sheet, row, column] = cell else {
            return 0;
        };
        // A reason left by an earlier evaluation is not this formula's.
        super::calc_reason::take_calc_reason();
        let preview = self.preview_formula(SheetHandle::from_raw(sheet), row, column, source);
        let reason = super::calc_reason::take_calc_reason();
        let shows_calc = preview.kind == FormulaPreviewKind::Error
            && preview.text.as_deref() == Some(FormulaError::Calc.shown_text());
        if !shows_calc {
            return 0;
        }
        reason.map_or(0, u8::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum TrialValue<'a> {
    Blank,
    Number(f64),
    Text(&'a str),
    Boolean(bool),
}

impl CellStore {
    #[must_use]
    pub fn preview_formula_with_fields(
        &mut self,
        cell: &[u32],
        source: &str,
        kind: u8,
        number: f64,
        text: &str,
        out: &mut [f64],
    ) -> Option<String> {
        let &[sheet, row, column] = cell else {
            return None;
        };
        let value = match kind {
            1 => TrialValue::Number(number),
            2 => TrialValue::Text(text),
            3 => TrialValue::Boolean(number != 0.0),
            _ => TrialValue::Blank,
        };
        let preview =
            self.preview_formula_with((SheetHandle::from_raw(sheet), row, column), source, value);
        for (slot, field) in out.iter_mut().zip(preview.fields()) {
            *slot = field;
        }
        preview.text
    }
}

impl CellStore {
    /// Evaluates as if the cell held `value`, as a data validation custom formula checks a typed
    /// value before it is stored. Every other formula keeps its stored result. A paged sheet gives
    /// no preview (`Loading`).
    pub(crate) fn preview_formula_with(
        &mut self,
        (sheet, row, column): (SheetHandle, u32, u32),
        source: &str,
        value: TrialValue<'_>,
    ) -> FormulaPreview {
        let (kind, payload) = match value {
            TrialValue::Blank => (KIND_EMPTY, 0),
            TrialValue::Number(number) => (KIND_NUMBER, encode_num(number)),
            TrialValue::Boolean(flag) => (KIND_BOOL, encode_num(f64::from(u8::from(flag)))),
            TrialValue::Text(text) => (KIND_STRING, encode_str_id(self.intern(text))),
        };
        let (cell_row, cell_col) = (usize_from_u32(row), usize_from_u32(column));
        let Some(saved) = self.sheets.get_mut(sheet.index()).and_then(|data| {
            data.cells
                .show_dense_trial(cell_row, cell_col, kind, payload)
        }) else {
            return FormulaPreview::unavailable(FormulaPreviewStatus::Loading);
        };
        let preview = self.preview_formula(sheet, row, column, source);
        self.sheets[sheet]
            .cells
            .restore_dense_slot(cell_row, cell_col, saved);
        preview
    }
}

impl CellStore {
    /// A formula that needs more than the preview limits returns `CostLimit` rather than a partial
    /// answer.
    pub(crate) fn preview_formula(
        &self,
        sheet: SheetHandle,
        row: u32,
        column: u32,
        source: &str,
    ) -> FormulaPreview {
        if !is_within(source, Formula::UNITS_MAX) {
            return FormulaPreview::unavailable(FormulaPreviewStatus::CostLimit);
        }
        if self.sheets.get(sheet.index()).is_none() {
            return FormulaPreview::unavailable(FormulaPreviewStatus::Syntax);
        }
        let Ok(mut ast) = self.resolve_preview_ast(source, sheet, row, column) else {
            return FormulaPreview::unavailable(FormulaPreviewStatus::Syntax);
        };

        let scope = PreviewScope::enter();
        let _origin = FormulaOriginGuard::push((row, column));
        let _reads = super::reference::RuntimeReadPause::enter();
        let mut walk = SafetyWalk {
            store: self,
            sheet,
            scope: &scope,
            named: Vec::new(),
            refusal: None,
        };
        walk.visit(&ast, 0);
        if let Some(refusal) = walk.refusal {
            return FormulaPreview::unavailable(refusal);
        }
        // The shape checks read the marks that a stored formula's tree
        // carries, so the preview tree gets the same marks.
        shapes::mark(&mut ast, self.name_scope(sheet));

        let preview = self.evaluate_preview(&ast, sheet);
        if scope.exceeded() {
            return FormulaPreview::unavailable(FormulaPreviewStatus::CostLimit);
        }
        preview
    }
}

impl CellStore {
    fn evaluate_preview(&self, ast: &Ast, sheet: SheetHandle) -> FormulaPreview {
        let affected = FormulaWork::default();
        let mut results = FormulaResults::default();
        let mut pass = EvalPass {
            affected: &affected,
            results: &mut results,
        };

        let calculation = super::not_loaded::Calculation::start();
        let resolved = self.resolve_spill_refs(ast, sheet, &mut pass, 0);
        let (status, result, shape) =
            if ast_produces_array(&resolved, pass.shapes(self.name_scope(sheet))) {
                match self.eval_matrix_arg(&resolved, sheet, &mut pass, 0) {
                    // A one-cell array, such as a one-cell OFFSET, shows as its value.
                    Ok(matrix) if matrix.rows == 1 && matrix.columns == 1 => {
                        (FormulaPreviewStatus::Value, matrix.into_first(), (1, 1))
                    }
                    Ok(matrix) => {
                        let shape = (matrix.rows, matrix.columns);
                        (FormulaPreviewStatus::Array, matrix.into_first(), shape)
                    }
                    Err(error) => (FormulaPreviewStatus::Value, Value::Error(error), (1, 1)),
                }
            } else {
                let value = self.eval_ast(&resolved, sheet, &mut pass, 0);
                (FormulaPreviewStatus::Value, value, (1, 1))
            };
        // The preview shows what the cell would show: 0 for a reference to an empty cell.
        let value = super::cell_value(result);

        if calculation.waits() {
            return FormulaPreview::unavailable(FormulaPreviewStatus::Loading);
        }
        if let Value::Text(text) = &value {
            if super::preview_limits::text(text.len()).is_err() {
                return FormulaPreview::unavailable(FormulaPreviewStatus::CostLimit);
            }
        }
        FormulaPreview::value(status, value, shape)
    }
}

/// Refuses an unsafe call wherever it sits, before any of the formula runs.
struct SafetyWalk<'a> {
    store: &'a CellStore,
    sheet: SheetHandle,
    scope: &'a PreviewScope,
    named: Vec<NameUse>,
    refusal: Option<FormulaPreviewStatus>,
}

impl SafetyWalk<'_> {
    /// True once the formula is refused.
    fn name_refused(&mut self, used: NameUse, depth: usize) -> bool {
        if self.named.contains(&used) {
            return false;
        }
        self.named.push(used);
        let names = self.store.name_scope(self.sheet);
        let read = names.read(used);
        read.formula()
            .is_some_and(|expression| self.visit(expression, depth + 1))
    }

    fn visit(&mut self, ast: &Ast, depth: usize) -> bool {
        if depth > PREVIEW_NESTING || self.scope.charge_work(1).is_err() {
            return self.refuse(FormulaPreviewStatus::CostLimit);
        }

        if matches!(ast, Ast::Func(func, ..) if func.draws_random()) {
            return self.refuse(FormulaPreviewStatus::UnsafeFunction);
        }
        if let Ast::DefinedName(used, _) = ast {
            if self.name_refused(*used, depth) {
                return true;
            }
        }
        if let Ast::UnknownFunc(call) = ast {
            if self.unknown_call_refused(&call.name, depth) {
                return true;
            }
        }
        ast.any_child(&mut |child| self.visit(child, depth + 1))
    }

    /// A call the formula left unbound can be a defined name's LAMBDA, whose formula is walked
    /// once.
    fn unknown_call_refused(&mut self, name: &str, depth: usize) -> bool {
        if self
            .store
            .custom_functions
            .as_deref()
            .is_some_and(|functions| functions.contains_key(&name.to_ascii_uppercase()))
        {
            return self.refuse(FormulaPreviewStatus::UnsafeFunction);
        }

        if let Some(id) = self.store.bindings.names.formula_id(name, self.sheet) {
            // Only walked for what it calls, so its shape is not marked.
            let used = NameUse::unqualified(id);
            return self.visit(&Ast::DefinedName(used, false), depth + 1);
        }

        false
    }

    fn refuse(&mut self, status: FormulaPreviewStatus) -> bool {
        self.refusal.get_or_insert(status);
        true
    }
}
