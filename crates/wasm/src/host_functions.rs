//! Host functions written in JavaScript. `@sheetwrite/core/functions` decodes
//! and checks, because every bundle loads the engine's glue but not that module.

use std::rc::Rc;

use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_base::value::CellError;
use sheetwrite_engine::custom_function::CustomArgument;
use sheetwrite_engine::custom_function::CustomCallOrigin;
use sheetwrite_engine::custom_function::CustomFunction;
use sheetwrite_engine::Value;
use wasm_bindgen::prelude::*;

use crate::cell_store::CellStore;

// `@sheetwrite/core/functions` reads the same codes.
const KIND_BLANK: u8 = 0;
const KIND_NUMBER: u8 = 1;
const KIND_TEXT: u8 = 2;
const KIND_BOOLEAN: u8 = 3;

const NO_ORIGIN: u32 = u32::MAX;

/// Those Excel's custom functions may return, and `#BUSY!` for a running call.
const HOST_ERRORS: [CellError; 8] = [
    CellError::Null,
    CellError::DivZero,
    CellError::Value,
    CellError::Ref,
    CellError::Name,
    CellError::Num,
    CellError::Na,
    CellError::Busy,
];

#[wasm_bindgen]
extern "C" {
    type HostCallback;

    /// `shapes` holds `[rows, columns]` per argument. The result is tagged:
    /// `n` and a number, `s` and a text, `b1` or `b0`, `e` and an error
    /// (`e` alone is `#VALUE!`), or nothing for an empty result.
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
            .map(|argument| argument.rows() * argument.columns())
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

    fn push_argument(&mut self, argument: &CustomArgument) {
        self.shapes.extend([
            u32_from_usize(argument.rows()),
            u32_from_usize(argument.columns()),
        ]);

        for value in argument.values() {
            self.push(&value);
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
                self.push_text(error.shown_text());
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
            .map_or(Value::Error(CellError::Value), Value::number),
        ("s", text) => Value::text(text.to_owned()),
        ("b", "1") => Value::Bool(true),
        ("b", "0") => Value::Bool(false),
        ("e", code) => Value::Error(
            HOST_ERRORS
                .into_iter()
                .find(|error| error.shown_text() == code)
                .unwrap_or(CellError::Value),
        ),
        _ => Value::Error(CellError::Value),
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
            return self.0.store_for_old_calls().remove_custom_function(name);
        };

        let function = host_function(host_callback.unchecked_into(), volatile);

        if recalculate {
            self.0
                .store_for_old_calls()
                .install_custom_function(name, function)
        } else {
            self.0
                .store_for_old_calls()
                .insert_custom_function(name, function)
        }
    }

    /// Recalculates the formulas that call the host functions `names`, one
    /// name per line, and their dependents, once the host holds results of
    /// async calls. One string keeps the glue to the string passing that
    /// every bundle already loads.
    #[wasm_bindgen(js_name = recalculateHostCallers)]
    pub fn recalculate_host_callers(&mut self, names: &str) {
        let functions: Vec<String> = names.lines().map(str::to_owned).collect();
        self.0
            .store_for_old_calls()
            .recalculate_custom_callers(&functions);
    }
}
