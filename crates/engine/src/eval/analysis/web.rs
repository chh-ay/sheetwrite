//! The web functions that need no connection: ENCODEURL and FILTERXML.

mod evaluate;
mod xml;
mod xpath;

use crate::calc::Ast;
use crate::formula_slots::{FormulaResults, FormulaWork};
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, FormulaResult, Value};

use super::super::lift::ValueArgs;
use super::super::matrix::EvalMatrix;
use super::super::shape::ArrayShape;
use super::super::value::{number_from_text, text_from_value};
use super::super::Shapes;
use super::super::{EvalAt, EvalPass};
use evaluate::{Evaluator, Failure};
use xml::{is_xml_space, Document, Kind};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    ENCODEURL,
    FILTERXML,
}

/// Both functions take one value in each argument, so an array there runs
/// them once for each element.
pub(super) const fn value_args(_: Function) -> ValueArgs {
    ValueArgs::ALL
}

/// FILTERXML lists the nodes it finds; ENCODEURL returns one text.
pub(super) const fn produces_array(function: Function, _: &[Ast], _: Shapes<'_>) -> bool {
    matches!(function, Function::FILTERXML)
}

/// The longest text ENCODEURL returns; one character longer is `#VALUE!`.
const MAX_ENCODED_CHARS: usize = 32_766;

const FULLWIDTH_DIGITS: std::ops::RangeInclusive<char> = '\u{FF10}'..='\u{FF19}';

/// The largest number Excel reads from text; beyond it the text stays text.
const MAX_ENTERED_NUMBER: f64 = 9.999_999_999_999_99e307;

/// ENCODEURL: the UTF-8 bytes of the text, each written as `%XX` with
/// upper-case hex digits except ASCII letters, digits, `-`, `_` and `.`.
fn encode_url(text: &str) -> FormulaResult<String> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0xF)]));
        }
        if encoded.len() > MAX_ENCODED_CHARS {
            return Err(FormulaError::Value);
        }
    }
    Ok(encoded)
}

/// What FILTERXML shows for a node: the text directly inside it, each text
/// run trimmed of XML white space and each CDATA section as written, read
/// as a cell reads typed text. A node with no such text is `#VALUE!`.
fn node_value(document: &Document, node: u32) -> Value {
    let entry = document.node(node);
    let text: String = match entry.kind {
        Kind::Attribute => entry.text.trim_matches(is_xml_space).to_owned(),
        Kind::Root | Kind::Element => document
            .children(node)
            .map(|child| document.node(child))
            .filter_map(|child| match child.kind {
                Kind::Text => Some(child.text.trim_matches(is_xml_space)),
                Kind::CData => Some(&*child.text),
                Kind::Root
                | Kind::Element
                | Kind::Attribute
                | Kind::Comment
                | Kind::Instruction => None,
            })
            .collect(),
        Kind::Text | Kind::CData | Kind::Comment | Kind::Instruction => String::new(),
    };
    if text.is_empty() {
        return Value::Error(FormulaError::Value);
    }
    entered_value(text)
}

/// Text read as a cell reads what is typed into it: TRUE or FALSE in any
/// case, a number, a date or a time, or else the text itself.
fn entered_value(text: String) -> Value {
    // Excel reads only spaces around a typed number or logical value; other
    // white space, such as a no-break space, keeps the text as text.
    // Fullwidth digits stay text too.
    let trimmed = text.trim_matches(' ');
    let fullwidth = trimmed
        .chars()
        .any(|character| FULLWIDTH_DIGITS.contains(&character));
    if fullwidth || trimmed.len() != text.trim().len() {
        return Value::text(text);
    }
    if trimmed.eq_ignore_ascii_case("TRUE") {
        return Value::Bool(true);
    }
    if trimmed.eq_ignore_ascii_case("FALSE") {
        return Value::Bool(false);
    }
    match number_from_text(&text) {
        // `+ 0.0` turns -0 into 0: Excel has no negative zero.
        Ok(number) if number.abs() <= MAX_ENTERED_NUMBER => Value::number(number + 0.0),
        Ok(_) | Err(_) => Value::text(text),
    }
}

fn argument_text(
    store: &CellStore,
    ast: Option<&Ast>,
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<String> {
    let EvalAt { sheet, depth } = at;
    let value = ast.map_or(Value::Blank, |argument| {
        store.eval_ast(argument, sheet, pass, depth + 1)
    });
    Ok(text_from_value(&value)?.into_owned())
}

fn filter_xml(
    store: &CellStore,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<EvalMatrix> {
    let [xml_ast, xpath_ast] = arguments else {
        return Err(FormulaError::Value);
    };
    let source = argument_text(store, Some(xml_ast), at, pass)?;
    let path = argument_text(store, Some(xpath_ast), at, pass)?;
    let document = Document::parse(&source).map_err(|xml::Malformed| FormulaError::Value)?;
    let expression = xpath::parse(&path).map_err(|xpath::Invalid| FormulaError::Value)?;
    let nodes = Evaluator::new(&document)
        .select(&expression)
        .map_err(|failure| match failure {
            Failure::TooMuchWork => FormulaError::Num,
            Failure::Invalid => FormulaError::Value,
        })?;
    if nodes.is_empty() {
        return Err(FormulaError::Value);
    }
    EvalMatrix::validate_shape(nodes.len(), 1, 1, 0)?;
    let values = nodes
        .iter()
        .map(|&node| node_value(&document, node))
        .collect::<Vec<_>>();
    Ok(EvalMatrix::new(values.len(), 1, values))
}

pub(super) fn evaluate_ast(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let result = match function {
        Function::ENCODEURL => match arguments {
            [argument] => argument_text(store, Some(argument), at, pass)
                .and_then(|text| encode_url(&text))
                .map(Value::text),
            _ => Err(FormulaError::Value),
        },
        Function::FILTERXML => filter_xml(store, arguments, at, pass).map(EvalMatrix::into_first),
    };
    result.unwrap_or_else(Value::Error)
}

pub(super) fn evaluate_matrix(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> FormulaResult<EvalMatrix> {
    match function {
        Function::FILTERXML => filter_xml(store, arguments, at, pass),
        Function::ENCODEURL => Err(FormulaError::Value),
    }
}

/// The shape of the nodes FILTERXML finds, evaluated in a workspace of its
/// own, as the text family sizes its arrays.
pub(super) fn shape(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    outer: &mut EvalPass<'_>,
) -> FormulaResult<ArrayShape> {
    let affected = FormulaWork::default();
    let mut results = FormulaResults::default();
    results.swap_scratch(outer.results);
    let mut pass = EvalPass {
        affected: &affected,
        results: &mut results,
    };
    let evaluated = evaluate_matrix(store, function, arguments, EvalAt::new(sheet, 0), &mut pass);
    results.swap_scratch(outer.results);

    // Cells this formula reads may not be recalculated yet, so an error here
    // is not the result; the evaluation that follows gives it.
    Ok(evaluated.map_or(ArrayShape::CELL, |matrix| ArrayShape {
        rows: matrix.rows,
        columns: matrix.columns,
        cells: matrix.values.len(),
    }))
}

pub(super) fn bound(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    sheet: SheetHandle,
    pass: &mut EvalPass<'_>,
) -> Result<usize, FormulaError> {
    shape(store, function, arguments, sheet, pass).map(|shape| shape.cells)
}
