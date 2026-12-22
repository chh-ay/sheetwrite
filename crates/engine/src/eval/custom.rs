//! Host functions: formula names that the host registers at run time on one
//! store. Formulas keep only their source text, so a workbook that names a
//! function the host did not register evaluates it to `#NAME?`.
//!
//! The native build has no JavaScript adapter, so only the engine tests call
//! the accessors of `CustomArgument` and the install, insert and remove
//! methods; the WASM adapter uses them to register functions and to write each
//! argument's shape and values into the flat argument buffers.
#![cfg_attr(
    not(target_arch = "wasm32"),
    allow(
        dead_code,
        reason = "only the WASM adapter calls these outside the engine tests"
    )
)]

use super::matrix::EvalMatrix;
use super::place::current_formula_origin;
use super::{ast_produces_array, range_from_ast, CellStore, EvalAt, EvalPass};
use crate::calc::{parse, Ast};
use crate::sheet_handle::SheetHandle;
use crate::store::names::NameScope;
use crate::types::{CellKey, FormulaError, Value, FORMULA_RECURSION_LIMIT};
use rustc_hash::FxHashMap;
use std::rc::Rc;

/// One evaluated argument: a scalar is a 1 x 1 block. Values are row-major.
/// It owns the evaluated matrix, so the matrix memory counter keeps the
/// values until the host function returns.
pub(crate) struct CustomArgument {
    block: EvalMatrix,
}

impl CustomArgument {
    pub(crate) const fn rows(&self) -> usize {
        self.block.rows
    }

    pub(crate) const fn columns(&self) -> usize {
        self.block.columns
    }

    pub(crate) fn values(&self) -> &[Value] {
        &self.block.values
    }

    /// Whether both arguments hold the same values in the same shape.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        self.rows() == other.rows()
            && self.columns() == other.columns()
            && self.values() == other.values()
    }
}

/// The formula a host function call comes from: its sheet, and its cell, or
/// nothing for an expression that no cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CustomCallOrigin {
    pub(crate) sheet: SheetHandle,
    pub(crate) cell: Option<CellKey>,
}

pub(crate) type CustomImplementation = Rc<dyn Fn(&[CustomArgument], CustomCallOrigin) -> Value>;

pub(crate) struct CustomFunction {
    pub(crate) implementation: CustomImplementation,
    /// A volatile function recalculates on every edit and on the host clock
    /// barrier, as RAND does.
    pub(crate) volatile: bool,
}

pub(crate) type CustomFunctions = FxHashMap<String, CustomFunction>;

impl CellStore {
    /// Adds or replaces a host function, then recalculates the workbook.
    /// Returns `false`, and changes nothing, when
    /// [`Self::insert_custom_function`] refuses the name.
    pub(crate) fn install_custom_function(&mut self, name: &str, function: CustomFunction) -> bool {
        let installed = self.insert_custom_function(name, function);
        if installed {
            self.recompute_after_custom_change();
        }

        installed
    }

    /// Adds or replaces a host function without recalculating. A store that
    /// replaces another after a memory release already holds the calculated
    /// values, and a recalculation would draw new values for volatile formulas.
    ///
    /// A name that the parser reads as a built-in function or as something
    /// other than a call is refused, so a host function never hides a built-in
    /// function. A name that is also a cell reference (`A1`, `R1C1`) is refused
    /// as in Excel, because a sheet with more columns would read it as a
    /// reference.
    pub(crate) fn insert_custom_function(
        &mut self,
        raw_name: &str,
        function: CustomFunction,
    ) -> bool {
        let name = raw_name.to_ascii_uppercase();
        let is_call = matches!(
            parse(&format!("={name}()")),
            Ok(Ast::UnknownFunc(call)) if call.name == name && call.args.is_empty()
        );
        if !is_call || is_reference_like(&name) {
            return false;
        }

        self.custom_functions
            .get_or_insert_default()
            .insert(name, function);
        true
    }

    /// Removes a host function. Its callers then show `#NAME?`.
    pub(crate) fn remove_custom_function(&mut self, name: &str) -> bool {
        let removed = self
            .custom_functions
            .as_mut()
            .is_some_and(|functions| functions.remove(&name.to_ascii_uppercase()).is_some());
        if removed {
            self.recompute_after_custom_change();
        }

        removed
    }

    /// The dependency graph does not record which formulas call which host
    /// function, so a change to the set recalculates every formula.
    fn recompute_after_custom_change(&mut self) {
        for sheet in &mut self.sheets {
            sheet.formulas.mark_all_dirty();
        }

        self.recompute_changed();
    }

    /// Recalculates the formulas that call a host function in `names`, and
    /// their dependents, as after an edit. An async host function settles
    /// here: its callers read the result the host now holds.
    pub(crate) fn recompute_custom_callers(&mut self, names: &[String]) {
        let seeds = self.mark_custom_callers(names);
        self.recompute_seed_sheets(&seeds);
    }

    /// Marks the formulas that call a host function in `functions` as dirty,
    /// and returns their sheets.
    fn mark_custom_callers(&mut self, functions: &[String]) -> Vec<SheetHandle> {
        let mut sheets = Vec::new();
        for (index, sheet) in SheetHandle::enumerate(self.sheets.iter_mut()) {
            let scope = NameScope::new(&self.bindings, index);
            let calls = |ast: &Ast| calls_custom(ast, scope, 0, functions);
            let keys: Vec<_> = sheet
                .formulas
                .iter(&self.formula_slots)
                .filter_map(|(key, entry)| entry.ast.as_ref().is_some_and(calls).then_some(key))
                .collect();
            if !keys.is_empty() {
                sheet.formulas.mark_cells_dirty(keys);
                sheets.push(index);
            }
        }

        sheets
    }

    /// Marks the formulas that call a volatile host function as dirty and
    /// adds their sheets to `seeds`. A formula entry records built-in
    /// volatility when it is parsed, but host functions can change after that,
    /// so this check reads the current set. It visits every formula only while
    /// a volatile host function is registered.
    pub(super) fn with_custom_volatile_seeds(
        &mut self,
        mut seeds: Vec<SheetHandle>,
    ) -> Vec<SheetHandle> {
        let Some(functions) = self.custom_functions.as_deref() else {
            return seeds;
        };
        let volatile: Vec<String> = functions
            .iter()
            .filter(|(_, function)| function.volatile)
            .map(|(name, _)| name.clone())
            .collect();
        if volatile.is_empty() {
            return seeds;
        }

        for index in self.mark_custom_callers(&volatile) {
            if !seeds.contains(&index) {
                seeds.push(index);
            }
        }

        seeds
    }

    /// Calls a host function, or the LAMBDA that a defined name holds when
    /// no host function has the name. An error argument of a host function
    /// propagates without a call, as in most built-in functions, so the host
    /// never receives error values.
    pub(super) fn eval_custom_function(
        &self,
        name: &str,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Value {
        let EvalAt { sheet, depth } = at;
        let Some(function) = self
            .custom_functions
            .as_deref()
            .and_then(|functions| functions.get(&name.to_ascii_uppercase()))
        else {
            return self.eval_named_lambda_call(name, arguments, at, pass);
        };

        let mut evaluated = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let names = self.name_scope(sheet);
            let block = if range_from_ast(argument, names).is_some()
                || ast_produces_array(argument, pass.shapes(names))
            {
                match self.eval_matrix_arg(argument, sheet, pass, depth + 1) {
                    Ok(matrix) => matrix,
                    Err(error) => return Value::Error(error),
                }
            } else {
                EvalMatrix::new(1, 1, vec![self.eval_ast(argument, sheet, pass, depth + 1)])
            };
            if let Some(Value::Error(error)) = block
                .values
                .iter()
                .find(|value| matches!(value, Value::Error(_)))
            {
                return Value::Error(*error);
            }

            evaluated.push(CustomArgument { block });
        }

        if let Some(result) = pass
            .results
            .runs
            .as_mut()
            .and_then(|runs| runs.repeated_host_call(name, &evaluated))
        {
            return result;
        }
        let origin = CustomCallOrigin {
            sheet,
            cell: current_formula_origin(),
        };
        let result = (function.implementation)(&evaluated, origin);
        if let Some(runs) = pass.results.runs.as_mut() {
            runs.keep_host_call(name, evaluated, &result);
        }
        result
    }

    /// A call of a defined name's LAMBDA that was left unbound in the
    /// formula, because the name held no formula when the formula was bound.
    #[cfg(feature = "analysis")]
    fn eval_named_lambda_call(
        &self,
        name: &str,
        arguments: &[Ast],
        at: EvalAt,
        pass: &mut EvalPass<'_>,
    ) -> Value {
        let sheet = at.sheet;
        let Some(id) = self.bindings.names.formula_id(name, sheet) else {
            return Value::Error(FormulaError::Name);
        };
        let mut call = Vec::with_capacity(arguments.len() + 1);
        // The callee of the call: a name that holds a LAMBDA, so no array.
        call.push(Ast::DefinedName(id, false));
        call.extend_from_slice(arguments);
        let invocation = super::analysis::lambda::Invocation::Call;
        super::analysis::lambda::evaluate(self, invocation, &call, at, pass)
    }

    #[cfg(not(feature = "analysis"))]
    fn eval_named_lambda_call(
        &self,
        _name: &str,
        _arguments: &[Ast],
        _at: EvalAt,
        _pass: &mut EvalPass<'_>,
    ) -> Value {
        Value::Error(FormulaError::Name)
    }
}

/// `A1`-style names: one to three letters, then digits. `R1C1`-style names:
/// `R`, optional digits, `C`, optional digits.
fn is_reference_like(name: &str) -> bool {
    let bytes = name.as_bytes();
    let letters = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_uppercase())
        .count();
    let a1 = (1..=3).contains(&letters)
        && bytes.len() > letters
        && bytes[letters..].iter().all(u8::is_ascii_digit);

    let r1c1 = name.strip_prefix('R').is_some_and(|after_r| {
        let after_row = after_r.trim_start_matches(|character: char| character.is_ascii_digit());
        after_row
            .strip_prefix('C')
            .is_some_and(|col_digits| col_digits.bytes().all(|byte| byte.is_ascii_digit()))
    });

    a1 || r1c1
}

/// Whether `ast`, or the formula of a defined name it reads, calls a host
/// function in `functions`, in any letter case. A walk deeper than formulas
/// may nest answers yes, so a recursive name recalculates instead of being
/// missed.
fn calls_custom(ast: &Ast, names: NameScope<'_>, depth: usize, functions: &[String]) -> bool {
    if depth > FORMULA_RECURSION_LIMIT {
        return true;
    }
    let deeper = |inner: &Ast| calls_custom(inner, names, depth + 1, functions);
    let any = |arguments: &[Ast]| arguments.iter().any(deeper);
    match ast {
        Ast::UnknownFunc(call) => {
            let crate::calc::UnknownCall {
                name,
                args: arguments,
            } = &**call;

            functions
                .iter()
                .any(|function| function.eq_ignore_ascii_case(name))
                || any(arguments)
        }
        Ast::Func(_, arguments, _) => any(arguments),
        Ast::Bin(_, left, right, _) | Ast::Cmp(_, left, right, _) => deeper(left) || deeper(right),
        Ast::Neg(inner, _) | Ast::Pos(inner, _) | Ast::Percent(inner, _) => deeper(inner),
        Ast::LetSlot { expression, .. } => deeper(expression),
        Ast::DefinedName(id, _) => names.read(*id).formula().is_some_and(deeper),
        Ast::Num(_)
        | Ast::Str(_)
        | Ast::Bool(_)
        | Ast::Error(_)
        | Ast::Missing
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
        | Ast::LetName { .. }
        | Ast::Array { .. } => false,
        #[cfg(feature = "analysis")]
        Ast::Parameter { .. } | Ast::RegexPattern(_) => false,
        #[cfg(feature = "analysis")]
        Ast::Lambda(definition) => deeper(&definition.body),
    }
}

/// The JavaScript side decodes arguments and checks results in
/// `@sheetwrite/core/functions`, so the engine glue that every bundle loads
/// gains one method and one import, and no conversion helpers.
#[cfg(target_arch = "wasm32")]
mod javascript {
    use super::{CellStore, CustomArgument, CustomCallOrigin, CustomFunction, FormulaError, Value};
    use crate::convert::u32_from_usize;
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;

    /// Cell kinds in the flat argument buffers; `@sheetwrite/core/functions`
    /// reads the same codes.
    const KIND_BLANK: u8 = 0;
    const KIND_NUMBER: u8 = 1;
    const KIND_TEXT: u8 = 2;
    const KIND_BOOLEAN: u8 = 3;

    /// The row the wrapper receives for a call that no cell holds.
    const NO_ORIGIN: u32 = u32::MAX;

    /// The errors a host function may return, as Excel's custom functions
    /// may, and `#BUSY!` while an async function has not returned.
    const HOST_ERRORS: [FormulaError; 8] = [
        FormulaError::Null,
        FormulaError::DivZero,
        FormulaError::Value,
        FormulaError::Ref,
        FormulaError::Name,
        FormulaError::Num,
        FormulaError::Na,
        FormulaError::Busy,
    ];

    #[wasm_bindgen]
    extern "C" {
        /// A host function wrapped by `@sheetwrite/core/functions`.
        type HostCallback;

        /// Calls the wrapper with every argument in flat buffers: `[rows,
        /// cols]` per argument, then one kind and one number per cell, and
        /// the text of text cells joined, with the end offset of each; then
        /// the sheet handle, row and column of the calling formula, with
        /// `NO_ORIGIN` as the row when no cell holds it. The wrapper returns
        /// the result as a tagged string: `n` and a number, `s` and a text,
        /// `b1` or `b0`, `e` and an error such as `#N/A` (`e` alone for
        /// `#VALUE!`), or nothing for an empty result.
        #[wasm_bindgen(method, js_name = call)]
        fn invoke(
            this: &HostCallback,
            context: &JsValue,
            shapes: &[u32],
            kinds: &[u8],
            numbers: &[f64],
            text: &str,
            text_ends: &[u32],
            sheet: u32,
            row: u32,
            column: u32,
        ) -> Option<String>;
    }

    struct FlatArguments {
        shapes: Vec<u32>,
        kinds: Vec<u8>,
        numbers: Vec<f64>,
        text: String,
        text_ends: Vec<u32>,
    }

    impl FlatArguments {
        fn new(arguments: &[CustomArgument]) -> Self {
            let cells = arguments
                .iter()
                .map(|argument| argument.values().len())
                .sum();
            let mut flat = Self {
                shapes: Vec::with_capacity(arguments.len() * 2),
                kinds: Vec::with_capacity(cells),
                numbers: Vec::with_capacity(cells),
                text: String::new(),
                text_ends: Vec::new(),
            };
            for argument in arguments {
                flat.push_argument(argument);
            }

            flat
        }

        /// Appends `argument`'s shape and its values.
        fn push_argument(&mut self, argument: &CustomArgument) {
            self.shapes.extend([
                u32_from_usize(argument.rows()),
                u32_from_usize(argument.columns()),
            ]);
            for value in argument.values() {
                self.push(value);
            }
        }

        fn push(&mut self, value: &Value) {
            let (kind, number) = match value {
                Value::Blank => (KIND_BLANK, 0.0),
                Value::Number(number) => (KIND_NUMBER, *number),
                Value::Bool(boolean) => (KIND_BOOLEAN, f64::from(u8::from(*boolean))),
                Value::Text(text) => {
                    self.push_text(text);
                    (KIND_TEXT, 0.0)
                }
                // Errors propagate before the call, so no argument holds one.
                Value::Error(error) => {
                    self.push_text(error.sentinel());
                    (KIND_TEXT, 0.0)
                }
            };
            self.kinds.push(kind);
            self.numbers.push(number);
        }

        fn push_text(&mut self, text: &str) {
            self.text.push_str(text);
            // UTF-16 offsets, because the wrapper slices a JavaScript string.
            let end = self.text_ends.last().copied().unwrap_or_default()
                + u32_from_usize(text.encode_utf16().count());
            self.text_ends.push(end);
        }
    }

    /// A tag the wrapper did not write is `#VALUE!`, so no result can stop
    /// recalculation.
    fn value_from_tagged(result: Option<String>) -> Value {
        let Some(tagged) = result else {
            return Value::Blank;
        };

        let (tag, body) = tagged.split_at(tagged.chars().next().map_or(0, char::len_utf8));
        match (tag, body) {
            ("n", number) => number
                .parse()
                .map_or(Value::Error(FormulaError::Value), Value::number),
            ("s", text) => Value::text(text.to_owned()),
            ("b", "1") => Value::Bool(true),
            ("b", "0") => Value::Bool(false),
            ("e", code) => Value::Error(
                HOST_ERRORS
                    .into_iter()
                    .find(|error| error.sentinel() == code)
                    .unwrap_or(FormulaError::Value),
            ),
            _ => Value::Error(FormulaError::Value),
        }
    }

    fn host_function(callback: HostCallback, volatile: bool) -> CustomFunction {
        CustomFunction {
            implementation: Rc::new(move |arguments, origin: CustomCallOrigin| {
                let flat = FlatArguments::new(arguments);
                let (row, column) = origin.cell.unwrap_or((NO_ORIGIN, NO_ORIGIN));
                value_from_tagged(callback.invoke(
                    &JsValue::UNDEFINED,
                    &flat.shapes,
                    &flat.kinds,
                    &flat.numbers,
                    &flat.text,
                    &flat.text_ends,
                    origin.sheet.raw(),
                    row,
                    column,
                ))
            }),
            volatile,
        }
    }

    #[wasm_bindgen]
    impl CellStore {
        /// Adds, replaces or removes (`callback` absent) a host function.
        /// `recalculate` is `false` only for a store that takes over the
        /// calculated values of another after a memory release. Returns
        /// `false` when the name cannot be a host function name, or when a
        /// removed name was not registered. One method keeps the engine glue
        /// that every bundle loads small.
        #[wasm_bindgen(js_name = setHostFunction)]
        #[expect(
            clippy::fn_params_excessive_bools,
            reason = "wasm-bindgen export: the host passes `volatile` and `recalculate` as JavaScript booleans"
        )]
        pub fn set_host_function(
            &mut self,
            name: &str,
            callback: Option<js_sys::Function>,
            volatile: bool,
            recalculate: bool,
        ) -> bool {
            let Some(host_callback) = callback else {
                return self.remove_custom_function(name);
            };

            let function = host_function(host_callback.unchecked_into(), volatile);
            if recalculate {
                self.install_custom_function(name, function)
            } else {
                self.insert_custom_function(name, function)
            }
        }

        /// Recalculates the formulas that call the host functions `names`, one
        /// name per line, and their dependents, once the host holds results of
        /// async calls. One string keeps the glue to the string passing that
        /// every bundle already loads.
        #[wasm_bindgen(js_name = recalculateHostCallers)]
        pub fn recalculate_host_callers(&mut self, names: &str) {
            let functions: Vec<String> = names.lines().map(str::to_owned).collect();
            self.reset_recalculation();
            self.keeping_circular_values(|store| store.recompute_custom_callers(&functions));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CustomArgument, CustomCallOrigin, CustomFunction, SheetHandle};
    use crate::eval::matrix_resource_stats;
    use crate::types::{FormulaError, Value};
    use crate::CellStore;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    fn function(implementation: impl Fn(&[CustomArgument]) -> Value + 'static) -> CustomFunction {
        CustomFunction {
            implementation: Rc::new(move |arguments, _| implementation(arguments)),
            volatile: false,
        }
    }

    fn text(store: &CellStore, sheet: u32, row: usize, column: usize) -> Option<String> {
        store.get_cell(sheet, row, column).string()
    }

    #[test]
    fn a_registered_function_calculates_and_follows_its_inputs() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, 2);
        store.set_number(sheet, 0, 0, 3.0, 0);
        store.set_formula(sheet, 0, 1, "=taxrate(A1)*2", 0);
        store.commit_sources();
        assert_eq!(text(&store, sheet, 0, 1).as_deref(), Some("#NAME?"));

        assert!(store.install_custom_function(
            "TaxRate",
            function(|arguments| match arguments[0].values()[0] {
                Value::Number(number) => Value::Number(number / 10.0),
                Value::Text(_) | Value::Bool(_) | Value::Blank | Value::Error(_) =>
                    Value::Error(FormulaError::Value),
            }),
        ));
        assert!((store.get_cell(sheet, 0, 1).num() - 0.6).abs() < 1e-12);

        store.set_number(sheet, 0, 0, 5.0, 0);
        store.commit_sources();
        assert!((store.get_cell(sheet, 0, 1).num() - 1.0).abs() < 1e-12);

        assert!(store.remove_custom_function("TAXRATE"));
        assert_eq!(text(&store, sheet, 0, 1).as_deref(), Some("#NAME?"));
        assert_eq!(
            store.formula_source(sheet, 0, 1).as_deref(),
            Some("=taxrate(A1)*2")
        );
    }

    #[test]
    fn ranges_arrive_as_accounted_row_major_blocks_and_error_arguments_skip_the_call() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 3);
        for (row, value) in [1.0, 2.0, 3.0, 4.0].chunks(2).enumerate() {
            store.set_number(sheet, row, 0, value[0], 0);
            store.set_number(sheet, row, 1, value[1], 0);
        }
        let calls = Rc::new(Cell::new(0));
        let shapes = Rc::new(RefCell::new(Vec::new()));
        let live_bytes = Rc::new(Cell::new(0));
        let (seen_calls, seen_shapes, seen_bytes) = (
            Rc::clone(&calls),
            Rc::clone(&shapes),
            Rc::clone(&live_bytes),
        );
        store.install_custom_function(
            "SHAPE",
            function(move |arguments| {
                seen_calls.set(seen_calls.get() + 1);
                seen_bytes.set(matrix_resource_stats()[0]);
                seen_shapes
                    .borrow_mut()
                    .extend(arguments.iter().map(|argument| {
                        (
                            argument.rows(),
                            argument.columns(),
                            argument.values().to_vec(),
                        )
                    }));
                Value::Blank
            }),
        );

        let before = matrix_resource_stats()[0];
        store.set_formula(sheet, 2, 0, "=SHAPE(A1:B2)", 0);
        store.set_formula(sheet, 2, 1, "=SHAPE(1/0)", 0);
        store.commit_sources();

        assert_eq!(calls.get(), 1);
        let numbers = [1.0, 2.0, 3.0, 4.0].map(Value::Number).to_vec();
        assert_eq!(*shapes.borrow(), vec![(2, 2, numbers)]);
        assert_eq!(text(&store, sheet, 2, 1).as_deref(), Some("#DIV/0!"));

        // The 2 x 2 block stays counted while the host function runs, and the
        // count returns to its start once the call ends.
        let block_bytes = u64::try_from(4 * size_of::<Value>()).unwrap();
        assert!(live_bytes.get() >= before + block_bytes);
        assert_eq!(matrix_resource_stats()[0], before);
    }

    #[test]
    fn a_volatile_function_recalculates_on_every_edit_and_built_in_names_are_refused() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(2, 2);
        let draws = Rc::new(Cell::new(0.0));
        let next = Rc::clone(&draws);
        store.set_formula(sheet, 0, 0, "=TICK()", 0);
        store.install_custom_function(
            "TICK",
            CustomFunction {
                implementation: Rc::new(move |_, _| {
                    next.set(next.get() + 1.0);
                    Value::Number(next.get())
                }),
                volatile: true,
            },
        );
        let first = store.get_cell(sheet, 0, 0).num();

        store.set_number(sheet, 1, 1, 9.0, 0);
        store.commit_sources();
        assert_eq!(store.get_cell(sheet, 0, 0).num(), first + 1.0);
        assert!(store.recompute_volatile(45_000.0));
        assert_eq!(store.get_cell(sheet, 0, 0).num(), first + 2.0);

        for name in ["SUM", "A1", "xfd99", "R1C1", "RC", "1X", "BAD NAME", ""] {
            assert!(
                !store.install_custom_function(name, function(|_| Value::Blank)),
                "{name}"
            );
        }
        for name in ["TAX.RATE", "_HELPER", "ABCD1", "RATE2X"] {
            assert!(
                store.install_custom_function(name, function(|_| Value::Blank)),
                "{name}"
            );
        }
    }

    #[test]
    fn settling_a_function_recalculates_its_callers_and_their_dependents_only() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, 3);
        let result = Rc::new(RefCell::new(Value::Error(FormulaError::Busy)));
        let origins = Rc::new(RefCell::new(Vec::new()));
        let other_calls = Rc::new(Cell::new(0));
        let (answer, seen_origins, seen_other) = (
            Rc::clone(&result),
            Rc::clone(&origins),
            Rc::clone(&other_calls),
        );
        store.install_custom_function(
            "LOOKUP.LATER",
            CustomFunction {
                implementation: Rc::new(move |_, origin| {
                    seen_origins.borrow_mut().push(origin);
                    answer.borrow().clone()
                }),
                volatile: false,
            },
        );
        store.install_custom_function(
            "OTHER",
            function(move |_| {
                seen_other.set(seen_other.get() + 1);
                Value::Number(1.0)
            }),
        );
        store.set_formula(sheet, 1, 2, "=IFERROR(lookup.later(),-1)", 0);
        store.set_formula(sheet, 2, 2, "=C2*2", 0);
        store.set_formula(sheet, 0, 0, "=OTHER()", 0);
        store.commit_sources();
        assert_eq!(text(&store, sheet, 2, 2), None);
        assert_eq!(store.get_cell(sheet, 2, 2).num(), -2.0);
        let calls_before = other_calls.get();

        result.replace(Value::Number(21.0));
        store.recompute_custom_callers(&["Lookup.Later".to_owned()]);

        assert_eq!(store.get_cell(sheet, 2, 2).num(), 42.0);
        assert_eq!(other_calls.get(), calls_before);
        assert_eq!(
            origins.borrow().last(),
            Some(&CustomCallOrigin {
                sheet: SheetHandle::from_raw(sheet),
                cell: Some((1, 2)),
            })
        );
    }
}
