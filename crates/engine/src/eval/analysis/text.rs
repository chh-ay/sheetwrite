use crate::formula_slots::FormulaResults;
use crate::sheet_handle::SheetHandle;
use std::rc::Rc;

use super::super::regex_patterns::{build_regex, ExtraSteps};

use super::super::almost_whole::{almost_whole, almost_whole_places};
use super::super::calc_reason::CalcReason;
use super::super::lift::ValueArgs;
use super::super::matrix::{optional_ast, range_from_ast, EvalMatrix, SPILL_MAX_CELLS};
use super::super::number_format::{format_number, general_text, round_decimal, Rounding};
use super::super::text::limited_text;
use super::super::value::{bool_from_value, number_from_value, text_from_value};
use super::super::Shapes;
use super::super::{EvalAt, EvalPass};
use crate::calc::Ast;
use crate::convert::{excel_integer, f64_from_i64};
use crate::regular_expression::{Detail, Match, Program, Search};
use crate::store::CellStore;
use crate::types::{EvalResult, FormulaError, Value};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    ARRAYTOTEXT,
    DOLLAR,
    FIXED,
    REGEXEXTRACT,
    REGEXREPLACE,
    REGEXTEST,
    TEXTAFTER,
    TEXTBEFORE,
    TEXTSPLIT,
    USDOLLAR,
    VALUETOTEXT,
}

/// An array of delimiters is a list to match any of, so it isn't lifted.
pub(super) const fn value_args(function: Function) -> ValueArgs {
    match function {
        Function::DOLLAR
        | Function::FIXED
        | Function::REGEXEXTRACT
        | Function::REGEXREPLACE
        | Function::REGEXTEST
        | Function::USDOLLAR
        | Function::VALUETOTEXT => ValueArgs::ALL,
        Function::TEXTAFTER | Function::TEXTBEFORE => ValueArgs::at(&[0, 2, 3, 4, 5]),
        Function::TEXTSPLIT => ValueArgs::at(&[0, 3, 4]),
        Function::ARRAYTOTEXT => ValueArgs::at(&[1]),
    }
}
const MAX_TEXT_CHARS: usize = 32_767;
const MAX_TEXT_BYTES: usize = MAX_TEXT_CHARS * 4;
const MAX_MATCH_WORK: usize = 2_000_000;
const MAX_DECIMALS: i64 = 127;
/// Any number rounds to 0 at this many places left of the point, so fewer
/// decimals change nothing.
const MIN_DECIMALS: i64 = -400;
/// The longest text DOLLAR and FIXED return; a longer one is `#VALUE!`.
const MAX_FIXED_CHARS: usize = 254;

struct Context<'a, 'p> {
    store: &'a CellStore,
    sheet: SheetHandle,
    pass: &'a mut EvalPass<'p>,
    /// Depth of the function call; its arguments evaluate one level deeper.
    depth: usize,
}

impl Context<'_, '_> {
    fn scalar(&mut self, arguments: &[Ast], index: usize, default: Value) -> Value {
        optional_ast(arguments, index).map_or(default, |ast| {
            self.store
                .eval_ast(ast, self.sheet, self.pass, self.depth + 1)
        })
    }

    fn text(
        &mut self,
        arguments: &[Ast],
        index: usize,
        default: &str,
    ) -> Result<String, FormulaError> {
        let text =
            text_from_value(&self.scalar(arguments, index, Value::text(default)))?.into_owned();
        if text.len() > MAX_TEXT_BYTES || text.chars().count() > MAX_TEXT_CHARS {
            return Err(FormulaError::Value);
        }
        Ok(text)
    }

    fn integer(
        &mut self,
        arguments: &[Ast],
        index: usize,
        default: i64,
        to_whole: fn(f64) -> f64,
    ) -> Result<i64, FormulaError> {
        let number =
            number_from_value(&self.scalar(arguments, index, Value::number(default as f64)))?;
        if number < i64::MIN as f64 || number >= i64::MAX as f64 {
            return Err(FormulaError::Value);
        }
        Ok(to_whole(number) as i64)
    }

    fn boolean(
        &mut self,
        arguments: &[Ast],
        index: usize,
        default: bool,
    ) -> Result<bool, FormulaError> {
        bool_from_value(&self.scalar(arguments, index, Value::Bool(default)))
    }

    fn matrix(&mut self, ast: &Ast) -> Result<EvalMatrix, FormulaError> {
        if self.is_array(ast) {
            self.store
                .eval_matrix_arg(ast, self.sheet, self.pass, self.depth + 1)
        } else {
            Ok(EvalMatrix::new(
                1,
                1,
                vec![self
                    .store
                    .eval_ast(ast, self.sheet, self.pass, self.depth + 1)],
            ))
        }
    }

    /// Whether `ast` is a range or gives an array.
    fn is_array(&self, ast: &Ast) -> bool {
        let names = self.store.name_scope(self.sheet);
        range_from_ast(ast, names).is_some()
            || super::super::array::ast_produces_array(ast, self.pass.shapes(names))
    }

    /// The delimiter argument of TEXTBEFORE and TEXTAFTER: one text, read
    /// as a scalar argument without a list to hold it, or the texts of an
    /// array or range to match any of.
    fn any_delimiter(&mut self, arguments: &[Ast]) -> Result<AnyDelimiter, FormulaError> {
        match optional_ast(arguments, 1) {
            Some(ast) if self.is_array(ast) => self.delimiter_list(ast).map(AnyDelimiter::Many),
            _ => self.text(arguments, 1, "").map(AnyDelimiter::One),
        }
    }

    fn delimiters(&mut self, arguments: &[Ast], index: usize) -> Result<Vec<String>, FormulaError> {
        let Some(ast) = optional_ast(arguments, index) else {
            return Ok(Vec::new());
        };
        let delimiters = self.delimiter_list(ast)?;
        if delimiters.iter().any(String::is_empty) {
            return Err(FormulaError::Value);
        }
        Ok(delimiters)
    }

    /// The texts of a delimiter argument: one value, or an array or range
    /// of delimiters to match any of.
    fn delimiter_list(&mut self, ast: &Ast) -> Result<Vec<String>, FormulaError> {
        let matrix = self.matrix(ast)?;
        let mut delimiters = Vec::new();
        let mut bytes = 0usize;
        for value in &matrix.values {
            let delimiter = text_from_value(value)?.into_owned();
            bytes = bytes
                .checked_add(delimiter.len())
                .ok_or(FormulaError::Num)?;
            if bytes > MAX_TEXT_BYTES {
                return Err(FormulaError::Num);
            }
            delimiters.push(delimiter);
        }
        Ok(delimiters)
    }
}

const fn arity(arguments: &[Ast], minimum: usize, maximum: usize) -> Result<(), FormulaError> {
    if arguments.len() < minimum || arguments.len() > maximum {
        Err(FormulaError::Value)
    } else {
        Ok(())
    }
}

fn text_value(text: String) -> Result<Value, FormulaError> {
    if text.len() > MAX_TEXT_BYTES || text.chars().count() > MAX_TEXT_CHARS {
        Err(FormulaError::Value)
    } else {
        super::super::preview_limits::text(text.len())?;
        Ok(Value::text(text))
    }
}

fn mode(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
    index: usize,
) -> Result<bool, FormulaError> {
    match number_from_value(&context.scalar(arguments, index, Value::number(0.0)))?.floor() {
        0.0 => Ok(false),
        1.0 => Ok(true),
        _ => Err(FormulaError::Value),
    }
}

// Compare original character spans so case folding cannot change byte offsets.
fn delimiter_length(
    text: &str,
    delimiter: &str,
    insensitive: bool,
    work: &mut usize,
) -> Result<Option<usize>, FormulaError> {
    *work = work.checked_add(delimiter.len()).ok_or(FormulaError::Num)?;
    if *work > MAX_MATCH_WORK {
        return Err(FormulaError::Num);
    }
    if !insensitive {
        return Ok(text.starts_with(delimiter).then_some(delimiter.len()));
    }
    let mut source = text.char_indices();
    let mut end = 0;
    for expected in delimiter.chars() {
        let Some((offset, actual)) = source.next() else {
            return Ok(None);
        };
        if !actual.to_lowercase().eq(expected.to_lowercase()) {
            return Ok(None);
        }
        end = offset + actual.len_utf8();
    }
    Ok(Some(end))
}

/// The delimiters of TEXTBEFORE and TEXTAFTER.
enum AnyDelimiter {
    One(String),
    Many(Vec<String>),
}

impl AnyDelimiter {
    fn as_slice(&self) -> &[String] {
        match self {
            Self::One(delimiter) => std::slice::from_ref(delimiter),
            Self::Many(delimiters) => delimiters,
        }
    }
}

fn first_delimiter_length(
    text: &str,
    delimiters: &[String],
    insensitive: bool,
    work: &mut usize,
) -> Result<Option<usize>, FormulaError> {
    for delimiter in delimiters {
        if let Some(length) = delimiter_length(text, delimiter, insensitive, work)? {
            return Ok(Some(length));
        }
    }
    Ok(None)
}

/// Whether TEXTSPLIT keeps the empty text between two adjacent delimiters.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EmptyParts {
    Keep,
    Skip,
}

fn split_parts<'a>(
    text: &'a str,
    delimiters: &[String],
    insensitive: bool,
    empty: EmptyParts,
    work: &mut usize,
) -> Result<Vec<&'a str>, FormulaError> {
    if delimiters.is_empty() {
        return Ok(vec![text]);
    }
    if !insensitive && delimiters.len() == 1 && text.is_ascii() {
        let delimiter = &delimiters[0];
        let mut parts = Vec::new();
        let mut comparisons = 0usize;
        for (index, part) in text.split(delimiter).enumerate() {
            // Charge what the general scanner would: one comparison per character of each
            // part, and one per match. In ASCII text each byte is one character.
            comparisons += part.len() + usize::from(index != 0);
            if empty == EmptyParts::Keep || !part.is_empty() {
                parts.push(part);
            }
        }
        *work = comparisons
            .checked_mul(delimiter.len())
            .and_then(|cost| work.checked_add(cost))
            .ok_or(FormulaError::Num)?;
        if *work > MAX_MATCH_WORK {
            return Err(FormulaError::Num);
        }
        return Ok(parts);
    }
    let mut parts = Vec::new();
    let mut start = 0;
    let mut offset = 0;
    while offset < text.len() {
        if let Some(length) =
            first_delimiter_length(&text[offset..], delimiters, insensitive, work)?
        {
            if empty == EmptyParts::Keep || start != offset {
                parts.push(&text[start..offset]);
            }
            offset += length;
            start = offset;
        } else {
            offset += text[offset..]
                .chars()
                .next()
                .ok_or(FormulaError::Value)?
                .len_utf8();
        }
    }
    if empty == EmptyParts::Keep || start != text.len() {
        parts.push(&text[start..]);
    }
    Ok(parts)
}

fn before_after(
    context: &mut Context<'_, '_>,
    function: Function,
    arguments: &[Ast],
) -> Result<Value, FormulaError> {
    arity(arguments, 2, 6)?;
    let text = context.text(arguments, 0, "")?;
    let delimiter = context.any_delimiter(arguments)?;
    let delimiters = delimiter.as_slice();
    let instance = context.integer(arguments, 2, 1, almost_whole)?;
    let insensitive = mode(context, arguments, 3)?;
    let match_end = mode(context, arguments, 4)?;
    if text.is_empty() {
        return empty_text_before_after(context, arguments, delimiters, instance);
    }
    if instance == 0 || instance.unsigned_abs() > text.chars().count() as u64 {
        return Err(FormulaError::Value);
    }
    let is_before = function == Function::TEXTBEFORE;
    // An empty delimiter matches at once.
    if delimiters.iter().any(String::is_empty) {
        return text_value(if is_before == (instance > 0) {
            String::new()
        } else {
            text
        });
    }
    let mut matches = Vec::new();
    let mut work = 0;
    let mut offset = 0;
    if instance > 0 {
        while offset < text.len() {
            if let Some(length) =
                first_delimiter_length(&text[offset..], delimiters, insensitive, &mut work)?
            {
                matches.push((offset, offset + length));
                offset += length;
            } else {
                offset += text[offset..]
                    .chars()
                    .next()
                    .ok_or(FormulaError::Value)?
                    .len_utf8();
            }
        }
        if match_end {
            matches.push((text.len(), text.len()));
        }
    } else {
        let mut boundary = text.len();
        for (position, _) in text.char_indices().rev() {
            if let Some(length) = first_delimiter_length(
                &text[position..boundary],
                delimiters,
                insensitive,
                &mut work,
            )? {
                matches.push((position, position + length));
                boundary = position;
            }
        }
        if match_end {
            matches.push((0, 0));
        }
    }
    if let Some(&(start, end)) = matches.get(instance.unsigned_abs() as usize - 1) {
        text_value(if is_before {
            text[..start].to_string()
        } else {
            text[end..].to_string()
        })
    } else {
        not_found(context, arguments)
    }
}

/// TEXTBEFORE and TEXTAFTER of empty text: only an empty delimiter matches,
/// giving empty text, and the end of the text never counts as one. An
/// instance that is given is #VALUE!: empty text has no place for it
/// (verified in Excel 16.0.20625).
fn empty_text_before_after(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
    delimiters: &[String],
    instance: i64,
) -> Result<Value, FormulaError> {
    if instance <= 0 || optional_ast(arguments, 2).is_some() {
        return Err(FormulaError::Value);
    }
    if delimiters.iter().any(String::is_empty) {
        return Ok(Value::text(""));
    }
    not_found(context, arguments)
}

/// The `if_not_found` argument of TEXTBEFORE and TEXTAFTER, or #N/A.
fn not_found(context: &mut Context<'_, '_>, arguments: &[Ast]) -> Result<Value, FormulaError> {
    if optional_ast(arguments, 5).is_some() {
        Ok(context.scalar(arguments, 5, Value::Blank))
    } else {
        Err(FormulaError::Na)
    }
}

fn fixed(
    context: &mut Context<'_, '_>,
    function: Function,
    arguments: &[Ast],
) -> Result<Value, FormulaError> {
    arity(
        arguments,
        1,
        if function == Function::FIXED { 3 } else { 2 },
    )?;
    let dollar = matches!(function, Function::DOLLAR | Function::USDOLLAR);
    let number = number_from_value(&context.scalar(arguments, 0, Value::Blank))?;
    // DOLLAR reads decimals left empty, as in DOLLAR(1,), as 0; FIXED as 2.
    let empty_decimals = matches!(arguments.get(1), Some(Ast::Missing));
    let default_decimals = if dollar && empty_decimals { 0.0 } else { 2.0 };
    let requested = almost_whole_places(number_from_value(&context.scalar(
        arguments,
        1,
        Value::number(default_decimals),
    ))?);
    if requested > f64_from_i64(MAX_DECIMALS) {
        return Err(FormulaError::Value);
    }
    let decimals = excel_integer(requested.max(f64_from_i64(MIN_DECIMALS)))?;
    let no_commas = function == Function::FIXED && context.boolean(arguments, 2, false)?;
    let places_kept = i32::try_from(decimals)?;
    let rounded = round_decimal(number, places_kept, Rounding::Nearest);
    if !rounded.is_finite() {
        return Err(FormulaError::Num);
    }
    let places = decimals.max(0) as usize;
    let digits = if places == 0 {
        String::from("0")
    } else {
        format!("0.{}", "0".repeat(places))
    };
    let code = if dollar {
        format!("$#,##{digits};($#,##{digits})")
    } else if no_commas {
        digits
    } else {
        format!("#,##{digits}")
    };
    let formatted = format_number(rounded, &code)?.ok_or(FormulaError::Value)?;
    // DOLLAR keeps the parentheses of a negative amount that rounds to zero,
    // as ($0.00); FIXED drops the sign.
    let text = if dollar && rounded == 0.0 && number < 0.0 {
        format!("({formatted})")
    } else {
        formatted
    };
    if text.chars().count() > MAX_FIXED_CHARS {
        return Err(FormulaError::Value);
    }
    text_value(text)
}

/// Writes `value` at the end of `output`, so ARRAYTOTEXT builds one string, not one per
/// cell. Only a number allocates, in `general_text`. A blank writes nothing in either
/// format: `VALUETOTEXT(A1,1)` of an empty A1 is empty text (verified in Excel
/// 16.0.20625).
fn serialize(output: &mut String, value: &Value, strict: bool) -> Result<(), FormulaError> {
    match value {
        Value::Text(text) if strict => {
            output.push('"');
            for part in text.split_inclusive('"') {
                output.push_str(part);
                if part.ends_with('"') {
                    output.push('"');
                }
            }
            output.push('"');
        }
        Value::Text(text) => output.push_str(text),
        Value::Error(error) => output.push_str(error.shown_text()),
        Value::Number(number) if number.is_finite() => {
            output.push_str(&general_text(*number));
        }
        Value::Number(_) => return Err(FormulaError::Num),
        Value::Bool(boolean) => output.push_str(if *boolean { "TRUE" } else { "FALSE" }),
        Value::Blank => {}
    }
    Ok(())
}

fn to_text(
    context: &mut Context<'_, '_>,
    function: Function,
    arguments: &[Ast],
) -> Result<Value, FormulaError> {
    arity(arguments, 1, 2)?;
    let strict = mode(context, arguments, 1)?;
    if function == Function::VALUETOTEXT {
        let mut output = String::new();
        serialize(
            &mut output,
            &context.scalar(arguments, 0, Value::Blank),
            strict,
        )?;
        return written_text(output);
    }
    let matrix = array_to_text_source(context, &arguments[0])?;
    let mut output = String::new();
    if strict {
        output.push('{');
    }
    let (row_separator, column_separator) = if strict { (";", ",") } else { (", ", ", ") };
    for row in 0..matrix.rows {
        if row != 0 {
            output.push_str(row_separator);
        }
        for column in 0..matrix.columns {
            if column != 0 {
                output.push_str(column_separator);
            }
            serialize(
                &mut output,
                &matrix.values[row * matrix.columns + column],
                strict,
            )?;
            // Past this many bytes the text is past Excel's limit already.
            if output.len() > MAX_TEXT_BYTES {
                return Err(FormulaError::Calc);
            }
        }
    }
    if strict {
        output.push('}');
    }
    written_text(output)
}

/// The text VALUETOTEXT or ARRAYTOTEXT writes, `#CALC!` past Excel's longest
/// text ([`limited_text`]).
fn written_text(text: String) -> Result<Value, FormulaError> {
    super::super::preview_limits::text(text.len())?;
    Ok(limited_text(text, FormulaError::Calc))
}

/// The values ARRAYTOTEXT writes. A single value, or a single cell, gives
/// its own error, and an empty one is #VALUE!: `ARRAYTOTEXT(1/0)` is #DIV/0!
/// while `ARRAYTOTEXT({1,2}/0)` writes the errors as text (verified in Excel
/// 16.0.20625).
fn array_to_text_source(
    context: &mut Context<'_, '_>,
    source: &Ast,
) -> Result<EvalMatrix, FormulaError> {
    let names = context.store.name_scope(context.sheet);
    let is_single_value = range_from_ast(source, names).map_or_else(
        || !context.is_array(source),
        |range| range.row_start == range.row_end && range.col_start == range.col_end,
    );
    let matrix = context.matrix(source)?;
    if is_single_value {
        match matrix.values.first() {
            Some(Value::Error(error)) => return Err(*error),
            Some(Value::Blank) => return Err(FormulaError::Value),
            Some(Value::Number(_) | Value::Text(_) | Value::Bool(_)) | None => {}
        }
    }
    Ok(matrix)
}

/// The compiled program for a REGEX call's pattern. A literal pattern uses
/// the program its formulas share. A computed pattern reuses a program this
/// pass compiled for the same pattern and case mode, or compiles one and keeps
/// it in the pass's small table of recent programs.
fn compile_regex(
    results: &mut FormulaResults,
    arguments: &[Ast],
    pattern: &str,
    insensitive: bool,
) -> Result<Rc<Program>, FormulaError> {
    let shared = match arguments.get(1) {
        Some(Ast::RegexPattern(shared)) => Some(shared),
        _ => None,
    };
    if let Some(kept) = shared.and_then(|written| written.kept(insensitive)) {
        return kept;
    }

    if let Some(program) = results.pass_regex(pattern, insensitive) {
        return Ok(program);
    }

    let compiled = build_regex(pattern, insensitive, results.extra_regex_steps());
    if let Some(written) = shared {
        written.keep(insensitive, &compiled);
    }

    let program = compiled?;
    results.share_regex(pattern, insensitive, Rc::clone(&program));
    Ok(program)
}

/// Lets `read` search `text`.
fn with_search<'t, T>(
    context: &mut Context<'_, '_>,
    program: &Program,
    text: &'t str,
    detail: Detail,
    read: impl FnOnce(&mut Search<'_, 't>) -> Result<T, FormulaError>,
) -> Result<T, FormulaError> {
    const STEPS_PER_TEXT_BYTE: usize = 4;

    let extra = context.pass.results.extra_regex_steps();
    let (result, steps) = extra.lend(text, |steps_left| {
        let mut search = Search::new(program, text, detail, *steps_left);
        let result = read(&mut search);
        let steps = *steps_left - search.steps_left();

        *steps_left = search.steps_left();
        (result, steps)
    });

    super::super::preview_limits::text(steps.div_ceil(STEPS_PER_TEXT_BYTE))?;
    result
}

/// The lookup value of XLOOKUP or XMATCH as a pattern, with the steps that
/// this recalculation's patterns have taken: a lookup reads its list while it
/// borrows the pass, so it carries them until [`lookup_pattern_end_family`].
pub(in crate::eval) struct LookupPattern {
    program: Rc<Program>,
    extra: ExtraSteps,
    took_too_long: bool,
}

/// The suffix keeps this and the two functions after it out of line, in the
/// text family's module with the REGEX functions.
#[inline(never)]
pub(in crate::eval) fn lookup_pattern_family(
    results: &mut FormulaResults,
    pattern: &str,
) -> Result<LookupPattern, FormulaError> {
    let program = compile_regex(results, &[], pattern, false)?;
    let extra = std::mem::take(results.extra_regex_steps());

    Ok(LookupPattern {
        program,
        extra,
        took_too_long: false,
    })
}

/// Whether `text` ends the search: it matches, or searching it took too long,
/// which [`lookup_pattern_end_family`] reports.
#[inline(never)]
pub(in crate::eval) fn lookup_pattern_matches_family(
    pattern: &mut LookupPattern,
    text: &str,
) -> bool {
    let LookupPattern { program, extra, .. } = pattern;
    let found = extra.lend(text, |steps_left| {
        let mut search = Search::new(program, text, Detail::Existence, *steps_left);
        let found = search.has_match();

        *steps_left = search.steps_left();
        found
    });

    pattern.took_too_long = found.is_err();
    found.unwrap_or(true)
}

/// Gives the steps back to the pass; `#VALUE!` when the search took too long.
#[inline(never)]
pub(in crate::eval) fn lookup_pattern_end_family(
    results: &mut FormulaResults,
    pattern: LookupPattern,
) -> Result<(), FormulaError> {
    *results.extra_regex_steps() = pattern.extra;
    if pattern.took_too_long {
        return Err(FormulaError::Value);
    }

    Ok(())
}

fn append_text(output: &mut String, text: &str) -> Result<(), FormulaError> {
    if output
        .len()
        .checked_add(text.len())
        .is_none_or(|bytes| bytes > MAX_TEXT_BYTES)
    {
        return Err(FormulaError::Value);
    }
    output.push_str(text);
    Ok(())
}

fn append_replacement(
    output: &mut String,
    mut replacement: &str,
    found: &Match<'_, '_>,
) -> Result<(), FormulaError> {
    while let Some(position) = replacement.find('$') {
        append_text(output, &replacement[..position])?;
        replacement = &replacement[position + 1..];
        if let Some(rest) = replacement.strip_prefix('$') {
            append_text(output, "$")?;
            replacement = rest;
            continue;
        }
        let reference_length = replacement.bytes().take_while(u8::is_ascii_digit).count();
        if reference_length == 0 {
            append_text(output, "$")?;
            continue;
        }
        #[expect(clippy::map_err_ignore, reason = "a bad capture number is #VALUE!")]
        let index = replacement[..reference_length]
            .parse::<usize>()
            .map_err(|_| FormulaError::Value)?;
        if let Some(group) = found.group(index) {
            append_text(output, group)?;
        }
        replacement = &replacement[reference_length..];
    }
    append_text(output, replacement)
}

fn regex_scalar(
    context: &mut Context<'_, '_>,
    function: Function,
    arguments: &[Ast],
) -> Result<Value, FormulaError> {
    arity(
        arguments,
        if function == Function::REGEXREPLACE {
            3
        } else {
            2
        },
        if function == Function::REGEXREPLACE {
            5
        } else {
            3
        },
    )?;
    let text = context.text(arguments, 0, "")?;
    let pattern = context.text(arguments, 1, "")?;
    let insensitive = mode(
        context,
        arguments,
        if function == Function::REGEXREPLACE {
            4
        } else {
            2
        },
    )?;
    let program = compile_regex(context.pass.results, arguments, &pattern, insensitive)?;
    if function == Function::REGEXTEST {
        return with_search(context, &program, &text, Detail::Existence, |search| {
            Ok(Value::Bool(search.has_match()?))
        });
    }

    let replacement = context.text(arguments, 2, "")?;
    let occurrence = context.integer(arguments, 3, 0, f64::trunc)?;
    let selected = if occurrence < 0 {
        let count = with_search(context, &program, &text, Detail::Place, |search| {
            let mut count = 0;
            while search.next_match()?.is_some() {
                count += 1;
            }

            Ok(count)
        })?;
        occurrence.saturating_add(count)
    } else {
        occurrence - 1
    };

    let output = with_search(context, &program, &text, Detail::Groups, |search| {
        let mut output = String::new();
        let mut copied = 0;
        let mut index = 0;
        while let Some(found) = search.next_match()? {
            if occurrence == 0 || index == selected {
                let place = found.place(0).ok_or(FormulaError::Value)?;
                append_text(&mut output, &text[copied..place.start])?;
                append_replacement(&mut output, &replacement, &found)?;
                copied = place.end;
            }

            if occurrence != 0 && index >= selected {
                break;
            }

            index += 1;
        }

        append_text(&mut output, &text[copied..])?;
        Ok(output)
    })?;
    text_value(output)
}

fn whole_matches(
    search: &mut Search<'_, '_>,
    is_first_only: bool,
) -> Result<Vec<Value>, FormulaError> {
    let mut values = Vec::new();
    while let Some(found) = search.next_match()? {
        if values.len() >= SPILL_MAX_CELLS {
            return Err(FormulaError::Num);
        }

        values.push(Value::text(found.group(0).unwrap_or_default()));
        if is_first_only {
            break;
        }
    }

    Ok(values)
}

fn extract(context: &mut Context<'_, '_>, arguments: &[Ast]) -> Result<EvalMatrix, FormulaError> {
    arity(arguments, 2, 4)?;
    let text = context.text(arguments, 0, "")?;
    let pattern = context.text(arguments, 1, "")?;
    let return_mode = number_from_value(&context.scalar(arguments, 2, Value::number(0.0)))?.floor();
    if !matches!(return_mode, 0.0 | 1.0 | 2.0) {
        return Err(FormulaError::Value);
    }
    let insensitive = mode(context, arguments, 3)?;
    let program = compile_regex(context.pass.results, arguments, &pattern, insensitive)?;
    // Mode 2 gives the capture groups, so a pattern without one is refused.
    if return_mode == 2.0 && program.group_count() == 0 {
        return Err(FormulaError::Value);
    }
    let values = if return_mode == 2.0 {
        with_search(context, &program, &text, Detail::Groups, |search| {
            let Some(found) = search.next_match()? else {
                return Err(FormulaError::Na);
            };

            Ok((1..=program.group_count())
                .map(|group| Value::text(found.group(group).unwrap_or_default()))
                .collect())
        })?
    } else {
        let is_first_only = return_mode == 0.0;
        with_search(context, &program, &text, Detail::Place, |search| {
            whole_matches(search, is_first_only)
        })?
    };
    if values.is_empty() {
        return Err(FormulaError::Na);
    }
    checked_matrix(1, values.len(), values)
}

fn checked_matrix(
    rows: usize,
    columns: usize,
    values: Vec<Value>,
) -> Result<EvalMatrix, FormulaError> {
    EvalMatrix::validate_shape(rows, columns, 1, 0)?;
    let matrix = EvalMatrix::new(rows, columns, values);
    matrix.validate_copies(1)?;
    Ok(matrix)
}

fn text_split(
    context: &mut Context<'_, '_>,
    arguments: &[Ast],
) -> Result<EvalMatrix, FormulaError> {
    arity(arguments, 2, 6)?;
    let text = context.text(arguments, 0, "")?;
    // Excel splits no empty text: `TEXTSPLIT("",",")` is #VALUE! (verified
    // in Excel 16.0.20625).
    if text.is_empty() {
        return Err(FormulaError::Value);
    }
    let columns = context.delimiters(arguments, 1)?;
    let rows = context.delimiters(arguments, 2)?;
    if columns.is_empty() && rows.is_empty() {
        return Err(FormulaError::Value);
    }
    let empty = if context.boolean(arguments, 3, false)? {
        EmptyParts::Skip
    } else {
        EmptyParts::Keep
    };
    let insensitive = mode(context, arguments, 4)?;
    let padding = context.scalar(arguments, 5, Value::Error(FormulaError::Na));
    let mut work = 0;
    let row_parts = split_parts(&text, &rows, insensitive, empty, &mut work)?;
    let mut parts = Vec::new();
    let mut column_count = 0;
    for row in row_parts {
        let row_columns = split_parts(row, &columns, insensitive, empty, &mut work)?;
        column_count = column_count.max(row_columns.len());
        parts.push(row_columns);
    }
    if parts.is_empty() || column_count == 0 {
        return Err(CalcReason::EmptyArray.error());
    }
    let cells = EvalMatrix::validate_shape(parts.len(), column_count, 1, 0)?;
    let mut values = Vec::with_capacity(cells);
    for row in &parts {
        for column in 0..column_count {
            values.push(
                row.get(column)
                    .map_or_else(|| padding.clone(), |text| Value::text(*text)),
            );
        }
    }
    checked_matrix(parts.len(), column_count, values)
}

fn scalar_result(
    context: &mut Context<'_, '_>,
    function: Function,
    arguments: &[Ast],
) -> Result<Value, FormulaError> {
    match function {
        Function::TEXTBEFORE | Function::TEXTAFTER => before_after(context, function, arguments),
        Function::FIXED | Function::DOLLAR | Function::USDOLLAR => {
            fixed(context, function, arguments)
        }
        Function::VALUETOTEXT | Function::ARRAYTOTEXT => to_text(context, function, arguments),
        Function::REGEXTEST | Function::REGEXREPLACE => regex_scalar(context, function, arguments),
        Function::REGEXEXTRACT => extract(context, arguments).map(EvalMatrix::into_first),
        Function::TEXTSPLIT => text_split(context, arguments).map(EvalMatrix::into_first),
    }
}

pub(super) fn evaluate_ast(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> EvalResult {
    let EvalAt { sheet, depth } = at;
    scalar_result(
        &mut Context {
            store,
            sheet,
            pass,
            depth,
        },
        function,
        arguments,
    )
    .unwrap_or_else(Value::Error)
}

pub(super) const fn produces_array(function: Function, _args: &[Ast], _: Shapes<'_>) -> bool {
    matches!(function, Function::TEXTSPLIT | Function::REGEXEXTRACT)
}

pub(super) fn evaluate_matrix(
    store: &CellStore,
    function: Function,
    arguments: &[Ast],
    at: EvalAt,
    pass: &mut EvalPass<'_>,
) -> Result<EvalMatrix, FormulaError> {
    let EvalAt { sheet, depth } = at;
    let mut context = Context {
        store,
        sheet,
        pass,
        depth,
    };
    match function {
        Function::TEXTSPLIT => text_split(&mut context, arguments),
        Function::REGEXEXTRACT => extract(&mut context, arguments),
        Function::ARRAYTOTEXT
        | Function::DOLLAR
        | Function::FIXED
        | Function::REGEXREPLACE
        | Function::REGEXTEST
        | Function::TEXTAFTER
        | Function::TEXTBEFORE
        | Function::USDOLLAR
        | Function::VALUETOTEXT => Err(FormulaError::Value),
    }
}

#[cfg(test)]
mod tests {
    use crate::store::CellStore;

    /// Six patterns read from cells, each in both case modes, give every
    /// formula its own result, and an edited pattern recalculates each
    /// REGEX function and the wildcard criteria that read the same text.
    #[test]
    fn regex_and_wildcard_results_follow_their_own_patterns() {
        // https://support.microsoft.com/en-us/excel/functions/regextest-function
        // https://support.microsoft.com/en-us/excel/functions/countif-function
        let mut store = CellStore::new();
        let sheet = store.add_sheet(6, 8);
        let patterns = ["^a", "^b", "c$", "[0-9]+", "^AB", "x?y"];
        for (row, pattern) in patterns.into_iter().enumerate() {
            store.set_string(sheet, row, 0, pattern, 0);
            store.set_formula(
                sheet,
                row,
                1,
                &format!("=VALUETOTEXT(REGEXTEST(\"ab12c\",A{}))", row + 1),
                0,
            );
            store.set_formula(
                sheet,
                row,
                2,
                &format!("=VALUETOTEXT(REGEXTEST(\"ab12c\",A{},1))", row + 1),
                0,
            );
            store.set_formula(
                sheet,
                row,
                3,
                &format!("=REGEXREPLACE(\"ab12c\",A{},\"-\",,1)", row + 1),
                0,
            );
            store.set_formula(
                sheet,
                row,
                4,
                &format!("=IFNA(REGEXEXTRACT(\"ab12c\",A{},0,1),\"none\")", row + 1),
                0,
            );
        }
        store.set_formula(sheet, 6, 0, r#"=COUNTIF(A1:A6,"^?")"#, 0);
        store.set_formula(sheet, 7, 0, r#"=COUNTIF(A1:A6,"*$")"#, 0);
        store.recompute(sheet);

        let expected = [
            ["TRUE", "TRUE", "-b12c", "a"],
            ["FALSE", "FALSE", "ab12c", "none"],
            ["TRUE", "TRUE", "ab12-", "c"],
            ["TRUE", "TRUE", "ab-c", "12"],
            ["FALSE", "TRUE", "-12c", "ab"],
            ["FALSE", "FALSE", "ab12c", "none"],
        ];
        assert_rows(&store, sheet, &expected);
        assert_eq!(store.get_cell(sheet, 6, 0).num(), 2.0);
        assert_eq!(store.get_cell(sheet, 7, 0).num(), 1.0);

        store.set_string(sheet, 1, 0, "B1", 0);
        store.set_string(sheet, 2, 0, "^c", 0);
        store.recompute(sheet);

        let edited = [
            ["TRUE", "TRUE", "-b12c", "a"],
            ["FALSE", "TRUE", "a-2c", "b1"],
            ["FALSE", "FALSE", "ab12c", "none"],
            ["TRUE", "TRUE", "ab-c", "12"],
            ["FALSE", "TRUE", "-12c", "ab"],
            ["FALSE", "FALSE", "ab12c", "none"],
        ];
        assert_rows(&store, sheet, &edited);
        assert_eq!(store.get_cell(sheet, 6, 0).num(), 2.0);
        assert_eq!(store.get_cell(sheet, 7, 0).num(), 0.0);
    }

    fn assert_rows(store: &CellStore, sheet: u32, rows: &[[&str; 4]]) {
        for (row, columns) in rows.iter().enumerate() {
            for (offset, expected) in columns.iter().enumerate() {
                assert_eq!(
                    store.get_cell(sheet, row, offset + 1).string().as_deref(),
                    Some(*expected),
                    "row {row}, column {}",
                    offset + 1
                );
            }
        }
    }
}
