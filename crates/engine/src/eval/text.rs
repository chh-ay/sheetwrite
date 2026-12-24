//! Unicode code-point text functions with bounded output growth.

use crate::calc::Func;
use crate::convert::excel_integer;
use crate::families::{is_resident, Module};
use crate::types::{EvalResult, FormulaError, Value};

use super::almost_whole::{almost_whole, position_arg};
use super::functions::{
    bool_arg, integer_arg, number_arg, require_arity, text_arg, FuncAccumulator,
};
use super::preview_limits;
use super::value::{format_basic_text, number_from_text, read_number, text_from_value};
use super::wildcard::Wildcard;

const MAX_TEXT_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
/// The longest text a function returns in Excel, in UTF-16 units: an emoji
/// counts two (verified in Excel 16.0.20625).
const MAX_RESULT_UNITS: usize = 32_767;

/// Text longer than this many UTF-16 units is long text to Excel's older
/// functions: REPT refuses it as its text, TYPE says 64, ERROR.TYPE 3, and N
/// and T return `#VALUE!` for it (verified in Excel 16.0.20625).
const MAX_SHORT_TEXT_UNITS: usize = 255;

/// Whether `text` is long text ([`MAX_SHORT_TEXT_UNITS`]).
pub(super) fn is_long_text(text: &str) -> bool {
    text.len() > MAX_SHORT_TEXT_UNITS && text.encode_utf16().count() > MAX_SHORT_TEXT_UNITS
}

/// Whether `text` is longer than Excel's longest text result. Text of no
/// more bytes than that fits, since no character takes fewer UTF-8 bytes
/// than UTF-16 units, so only a long text is counted.
fn exceeds_text_limit(text: &str) -> bool {
    text.len() > MAX_RESULT_UNITS && text.encode_utf16().count() > MAX_RESULT_UNITS
}

/// `text` as a result, or `error` when it is longer than Excel's longest
/// text result: REPT, SUBSTITUTE and REPLACE return `#VALUE!`, CONCAT,
/// TEXTJOIN, VALUETOTEXT and ARRAYTOTEXT `#CALC!` (verified in Excel
/// 16.0.20625).
pub(super) fn limited_text(text: String, error: FormulaError) -> Value {
    if exceeds_text_limit(&text) {
        Value::Error(error)
    } else {
        Value::text(text)
    }
}

/// `text` cut to Excel's longest text result, as `&` and CONCATENATE cut
/// theirs (verified in Excel 16.0.20625). Inline: every `&` asks.
#[inline]
pub(super) fn truncated_text(text: String) -> Value {
    if text.len() > MAX_RESULT_UNITS {
        return cut_text(text);
    }
    Value::text(text)
}

/// The first [`MAX_RESULT_UNITS`] UTF-16 units of `text`, whole characters.
#[cold]
#[inline(never)]
fn cut_text(mut text: String) -> Value {
    let mut units = 0;
    let end = text
        .char_indices()
        .find(|(_, character)| {
            units += character.len_utf16();
            units > MAX_RESULT_UNITS
        })
        .map_or(text.len(), |(offset, _)| offset);
    text.truncate(end);
    Value::text(text)
}

/// The functions few workbooks use, which load on demand.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "`apply` sends only the functions listed here"
)]
#[inline(never)]
fn rare_text_family(func: Func, values: &FuncAccumulator) -> EvalResult {
    match func {
        Func::Clean => unary_text(values, clean_text),
        Func::Rept => repeat(values),
        Func::Char => character(values),
        Func::Code => code(values),
        Func::Unicode => code_point(values),
        Func::UniChar => unicode_character(values),
        Func::Proper => proper(values),
        Func::NumberValue => number_value(values),
        _ => Value::Error(FormulaError::Value),
    }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "functions outside this family are left to the caller; listing the 200 other Func variants adds nothing"
)]
pub(super) fn apply(func: Func, values: &FuncAccumulator) -> Option<EvalResult> {
    let result = match func {
        Func::Len => unary_text(values, |text| {
            Ok(Value::number(text.chars().count() as f64))
        }),
        Func::Left => left_right(values, false),
        Func::Right => left_right(values, true),
        Func::Mid => mid(values),
        Func::Concat => match concat(values) {
            Ok(text) => limited_text(text, FormulaError::Calc),
            Err(error) => Value::Error(error),
        },
        Func::Concatenate => concat(values).map_or_else(Value::Error, truncated_text),
        Func::Upper => unary_text(values, |text| change_case(text, true)),
        Func::Lower => unary_text(values, |text| change_case(text, false)),
        // Excel's TRIM removes only the space character (U+0020); line feeds,
        // tabs and no-break spaces stay.
        Func::Trim => unary_text(values, |text| {
            let mut output = String::new();
            for (index, part) in text.split(' ').filter(|part| !part.is_empty()).enumerate() {
                if index > 0 {
                    checked_push(&mut output, " ")?;
                }
                checked_push(&mut output, part)?;
            }
            Ok(Value::text(output))
        }),
        Func::Text => format_text(values),
        Func::Exact => {
            if let Err(error) = require_arity(values, 2, 2) {
                Value::Error(error)
            } else {
                match (text_arg(values, 0, None), text_arg(values, 1, None)) {
                    (Ok(left), Ok(right)) => Value::Bool(left == right),
                    (Err(error), _) | (_, Err(error)) => Value::Error(error),
                }
            }
        }
        Func::TextJoin => text_join(values),
        Func::Substitute => substitute(values),
        Func::Replace => replace(values),
        Func::Find => find_search(values, true),
        Func::Search => find_search(values, false),
        Func::Value => value(values),
        Func::Clean
        | Func::Rept
        | Func::Char
        | Func::Code
        | Func::Unicode
        | Func::UniChar
        | Func::Proper
        | Func::NumberValue => {
            if !is_resident(Module::Text) {
                return Some(Value::Error(FormulaError::Loading));
            }
            rare_text_family(func, values)
        }
        _ => return None,
    };
    Some(result)
}

fn unary_text(
    values: &FuncAccumulator,
    operation: impl FnOnce(&str) -> Result<Value, FormulaError>,
) -> Value {
    if let Err(error) = require_arity(values, 1, 1) {
        return Value::Error(error);
    }
    match text_arg(values, 0, None).and_then(|text| {
        preview_limits::text(text.len())?;
        operation(&text)
    }) {
        Ok(value) => value,
        Err(error) => Value::Error(error),
    }
}

fn bounded_text(text: &str) -> Result<Value, FormulaError> {
    if text.len() > MAX_TEXT_OUTPUT_BYTES {
        Err(FormulaError::Num)
    } else {
        preview_limits::text(text.len())?;
        Ok(Value::text(text))
    }
}

fn checked_push(output: &mut String, text: &str) -> Result<(), FormulaError> {
    let length = output
        .len()
        .checked_add(text.len())
        .filter(|length| *length <= MAX_TEXT_OUTPUT_BYTES)
        .ok_or(FormulaError::Num)?;
    preview_limits::text(text.len())?;
    output.try_reserve(length - output.len())?;
    output.push_str(text);
    Ok(())
}

fn checked_push_characters(
    output: &mut String,
    characters: impl Iterator<Item = char>,
) -> Result<(), FormulaError> {
    for character in characters {
        checked_push_character(output, character)?;
    }
    Ok(())
}

fn checked_push_character(output: &mut String, character: char) -> Result<(), FormulaError> {
    let additional = character.len_utf8();
    output
        .len()
        .checked_add(additional)
        .filter(|length| *length <= MAX_TEXT_OUTPUT_BYTES)
        .ok_or(FormulaError::Num)?;
    output.try_reserve(additional)?;
    output.push(character);
    Ok(())
}

fn change_case(text: &str, uppercase: bool) -> Result<Value, FormulaError> {
    let mut output = String::new();
    output.try_reserve(text.len().min(MAX_TEXT_OUTPUT_BYTES))?;
    for character in text.chars() {
        if uppercase {
            for transformed in character.to_uppercase() {
                checked_push_character(&mut output, transformed)?;
            }
        } else {
            for transformed in character.to_lowercase() {
                checked_push_character(&mut output, transformed)?;
            }
        }
    }
    Ok(Value::text(output))
}

fn clean_text(text: &str) -> Result<Value, FormulaError> {
    let mut output = String::new();
    output.try_reserve(text.len().min(MAX_TEXT_OUTPUT_BYTES))?;
    for character in text.chars() {
        if !matches!(character as u32, 0..=31) {
            checked_push_character(&mut output, character)?;
        }
    }
    Ok(Value::text(output))
}

/// A number of characters or repetitions, made whole by `to_whole`; `#VALUE!`
/// for anything below zero, even -1E-300.
fn count_arg(
    values: &FuncAccumulator,
    index: usize,
    default: Option<f64>,
    to_whole: fn(f64) -> f64,
) -> Result<usize, FormulaError> {
    let count = number_arg(values, index, default)?;
    if count < 0.0 {
        return Err(FormulaError::Value);
    }
    usize::try_from(excel_integer(to_whole(count))?).map_err(FormulaError::from)
}

fn left_right(values: &FuncAccumulator, right: bool) -> Value {
    if let Err(error) = require_arity(values, 1, 2) {
        return Value::Error(error);
    }
    let text = match text_arg(values, 0, None) {
        Ok(text) => text,
        Err(error) => return Value::Error(error),
    };
    let count = match count_arg(values, 1, Some(1.0), almost_whole) {
        Ok(count) => count,
        Err(error) => return Value::Error(error),
    };
    let slice = if right {
        &text[code_point_suffix(&text, count)..]
    } else {
        &text[..code_point_prefix(&text, count)]
    };
    bounded_text(slice).unwrap_or_else(Value::Error)
}

fn mid(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 3, 3) {
        return Value::Error(error);
    }
    let text = match text_arg(values, 0, None) {
        Ok(text) => text,
        Err(error) => return Value::Error(error),
    };
    let start = match integer_arg(values, 1, None) {
        Ok(start) if start > 0 => match usize::try_from(start - 1) {
            Ok(index) => index,
            Err(_) => return Value::Error(FormulaError::Value),
        },
        Ok(_) => return Value::Error(FormulaError::Value),
        Err(error) => return Value::Error(error),
    };
    let count = match count_arg(values, 2, None, f64::trunc) {
        Ok(count) => count,
        Err(error) => return Value::Error(error),
    };
    // A start past the end gives empty text, as in Excel.
    let Some(start_byte) = code_point_byte_offset(&text, start) else {
        return Value::text("");
    };
    let rest = &text[start_byte..];
    bounded_text(&rest[..code_point_prefix(rest, count)]).unwrap_or_else(Value::Error)
}

/// The byte length of the first `count` code points of `text`, or of all of
/// it when it has fewer.
fn code_point_prefix(text: &str, count: usize) -> usize {
    text.char_indices()
        .nth(count)
        .map_or(text.len(), |(offset, _)| offset)
}

/// The byte offset where the last `count` code points of `text` start, or 0
/// when it has fewer.
fn code_point_suffix(text: &str, count: usize) -> usize {
    let Some(last) = count.checked_sub(1) else {
        return text.len();
    };
    text.char_indices()
        .rev()
        .nth(last)
        .map_or(0, |(offset, _)| offset)
}

fn concat(values: &FuncAccumulator) -> Result<String, FormulaError> {
    if values.arg_count() == 0 {
        return Err(FormulaError::Value);
    }
    let mut output = String::new();
    for entry in values.entries() {
        checked_push(&mut output, &text_from_value(&entry.value)?)?;
    }
    Ok(output)
}

/// The longest text TEXT returns, in UTF-16 units; a longer result is
/// `#VALUE!` in Excel, whatever the value or code that made it (verified in
/// Microsoft 365 Excel 16.0).
const TEXT_RESULT_LIMIT: usize = 255;

fn format_text(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 2, 2) {
        return Value::Error(error);
    }
    let Some(value) = values.arg_value(0) else {
        return Value::Error(FormulaError::Value);
    };
    let format = match text_arg(values, 1, Some("")) {
        Ok(format) => format,
        Err(error) => return Value::Error(error),
    };
    match format_basic_text(value, &format) {
        Ok(text) if text.encode_utf16().count() > TEXT_RESULT_LIMIT => {
            Value::Error(FormulaError::Value)
        }
        Ok(text) => Value::text(text),
        Err(error) => Value::Error(error),
    }
}

fn text_join(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 3, 254) {
        return Value::Error(error);
    }
    // A missing delimiter is empty and a missing ignore_empty is TRUE:
    // `TEXTJOIN(,,"a","","b")` is "ab" in Excel 16.0. Several delimiters take
    // turns: `TEXTJOIN({",",";"},TRUE,"a","b","c")` is "a,b;c".
    let mut delimiters = values.arg(0).unwrap_or_default().iter().cycle();
    let ignore_empty = match bool_arg(values, 1, Some(true)) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let mut output = String::new();
    let mut wrote = false;
    for entry in values.entries_from_arg(2) {
        let text = match text_from_value(&entry.value) {
            Ok(text) => text,
            Err(error) => return Value::Error(error),
        };
        if ignore_empty && text.is_empty() {
            continue;
        }
        if wrote {
            let pushed = delimiters.next().map_or(Ok(()), |delimiter| {
                checked_push(&mut output, &text_from_value(&delimiter.value)?)
            });
            if let Err(error) = pushed {
                return Value::Error(error);
            }
        }
        if let Err(error) = checked_push(&mut output, &text) {
            return Value::Error(error);
        }
        wrote = true;
    }
    limited_text(output, FormulaError::Calc)
}

fn substitute(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 3, 4) {
        return Value::Error(error);
    }
    let text = match text_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let old = match text_arg(values, 1, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let new = match text_arg(values, 2, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    if old.is_empty() {
        return bounded_text(&text).unwrap_or_else(Value::Error);
    }
    let instance = if values.arg_count() == 4 {
        match position_arg(values, 3, None) {
            Ok(value) if value > 0 => match usize::try_from(value) {
                Ok(converted) => Some(converted),
                Err(_) => return Value::Error(FormulaError::Value),
            },
            Ok(_) => return Value::Error(FormulaError::Value),
            Err(error) => return Value::Error(error),
        }
    } else {
        None
    };
    let mut output = String::new();
    let mut cursor = 0;
    for (index, (offset, _)) in text.match_indices(&*old).enumerate() {
        if instance.is_none_or(|wanted| wanted == index + 1) {
            if let Err(error) = checked_push(&mut output, &text[cursor..offset])
                .and_then(|_| checked_push(&mut output, &new))
            {
                return Value::Error(error);
            }
            cursor = offset + old.len();
            if instance.is_some() {
                break;
            }
        }
    }
    if let Err(error) = checked_push(&mut output, &text[cursor..]) {
        return Value::Error(error);
    }
    limited_text(output, FormulaError::Value)
}

fn replace(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 4, 4) {
        return Value::Error(error);
    }
    let text = match text_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let start = match position_arg(values, 1, None) {
        Ok(value) if value > 0 => match usize::try_from(value - 1) {
            Ok(index) => index,
            Err(_) => return Value::Error(FormulaError::Value),
        },
        Ok(_) => return Value::Error(FormulaError::Value),
        Err(error) => return Value::Error(error),
    };
    let count = match position_arg(values, 2, None)
        .and_then(|count| usize::try_from(count).map_err(|_negative| FormulaError::Value))
    {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let replacement = match text_arg(values, 3, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    // A start past the end appends the replacement, as in Excel.
    let start_byte = code_point_byte_offset(&text, start).unwrap_or(text.len());
    let end_byte = code_point_byte_offset(&text[start_byte..], count)
        .map(|offset| start_byte + offset)
        .unwrap_or(text.len());
    let mut output = String::new();
    if let Err(error) = checked_push(&mut output, &text[..start_byte])
        .and_then(|_| checked_push(&mut output, &replacement))
        .and_then(|_| checked_push(&mut output, &text[end_byte..]))
    {
        return Value::Error(error);
    }
    limited_text(output, FormulaError::Value)
}

fn code_point_byte_offset(text: &str, index: usize) -> Option<usize> {
    if index == 0 {
        return Some(0);
    }
    let mut seen = 0usize;
    for (offset, _) in text.char_indices() {
        if seen == index {
            return Some(offset);
        }
        seen += 1;
    }
    (seen == index).then_some(text.len())
}

fn find_search(values: &FuncAccumulator, case_sensitive: bool) -> Value {
    if let Err(error) = require_arity(values, 2, 3) {
        return Value::Error(error);
    }
    let needle_text = match text_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let haystack_text = match text_arg(values, 1, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let start = match position_arg(values, 2, Some(1)) {
        Ok(value) if value > 0 => match usize::try_from(value - 1) {
            Ok(index) => index,
            Err(_) => return Value::Error(FormulaError::Value),
        },
        Ok(_) => return Value::Error(FormulaError::Value),
        Err(error) => return Value::Error(error),
    };
    if let Err(error) = preview_limits::text(haystack_text.len() + needle_text.len()) {
        return Value::Error(error);
    }
    let Some(start_byte) = code_point_byte_offset(&haystack_text, start) else {
        return Value::Error(FormulaError::Value);
    };
    let found = if case_sensitive {
        haystack_text[start_byte..]
            .find(&*needle_text)
            .map(|offset| start_byte + offset)
    } else {
        // Excel's SEARCH refuses long text to find, which FIND takes, and a
        // start past the last character, where FIND finds "".
        if is_long_text(&needle_text) || start_byte == haystack_text.len() {
            return Value::Error(FormulaError::Value);
        }
        match Wildcard::parse_lookup(&needle_text) {
            Ok(pattern) => pattern.find(&haystack_text, start_byte),
            Err(error) => return Value::Error(error),
        }
    };
    found.map_or(Value::Error(FormulaError::Value), |offset| {
        let position = start + haystack_text[start_byte..offset].chars().count() + 1;
        Value::number(position as f64)
    })
}

fn value(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 1, 1) {
        return Value::Error(error);
    }
    // An empty cell is 0, as Excel gives for VALUE of an empty cell; the
    // empty text "" is not a number.
    if matches!(values.arg_value(0), Some(Value::Blank)) {
        return Value::number(0.0);
    }
    let text = match text_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    number_from_text(&text).map_or_else(Value::Error, Value::number)
}

fn repeat(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 2, 2) {
        return Value::Error(error);
    }
    let text = match text_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let count = match count_arg(values, 1, None, f64::trunc) {
        Ok(count) => count,
        Err(error) => return Value::Error(error),
    };
    if is_long_text(&text) {
        return Value::Error(FormulaError::Value);
    }
    if text.is_empty() || count == 0 {
        return Value::text("");
    }
    // A result past Excel's longest text is #VALUE!, so the result's size
    // is known before it is built.
    let units = text.encode_utf16().count();
    if units.saturating_mul(count) > MAX_RESULT_UNITS {
        return Value::Error(FormulaError::Value);
    }
    let length = text.len().saturating_mul(count);
    if let Err(error) = preview_limits::text(length) {
        return Value::Error(error);
    }
    let mut output = String::new();
    if output.try_reserve_exact(length).is_err() {
        return Value::Error(FormulaError::Num);
    }
    for _ in 0..count {
        output.push_str(&text);
    }
    Value::text(output)
}

/// The characters of codes 128–159 in Windows code page 1252, which CHAR
/// and CODE use (Excel 16.0: `CHAR(128)` is "€"). The five codes the page
/// leaves unassigned stand for the control characters of the same number.
const WINDOWS_1252_HIGH: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The code CODE gives a character that code page 1252 lacks: `?`.
const UNMAPPED_CODE: u8 = b'?';

/// CHAR: the character of a code page 1252 code from 1 to 255.
fn character(values: &FuncAccumulator) -> Value {
    let code = match single_code(values, almost_whole) {
        Ok(code) => code,
        Err(error) => return Value::Error(error),
    };
    let Some(byte) = u8::try_from(code).ok().filter(|&byte| byte > 0) else {
        return Value::Error(FormulaError::Value);
    };
    let high = usize::from(byte).checked_sub(0x80);
    let shown = high
        .and_then(|index| WINDOWS_1252_HIGH.get(index).copied())
        .unwrap_or_else(|| char::from(byte));
    Value::text(shown.to_string())
}

/// UNICHAR: the character of a code point. A surrogate or a noncharacter
/// (U+FDD0–U+FDEF, and the last two code points of each plane) is `#N/A`,
/// a code outside Unicode `#VALUE!`, as in Excel 16.0.
fn unicode_character(values: &FuncAccumulator) -> Value {
    let code = match single_code(values, f64::trunc) {
        Ok(code) => code,
        Err(error) => return Value::Error(error),
    };
    let Some(point) = u32::try_from(code)
        .ok()
        .filter(|&point| (1..=u32::from(char::MAX)).contains(&point))
    else {
        return Value::Error(FormulaError::Value);
    };
    let noncharacter = (0xFDD0..=0xFDEF).contains(&point) || point & 0xFFFE == 0xFFFE;
    match char::from_u32(point).filter(|_| !noncharacter) {
        Some(shown) => Value::text(shown.to_string()),
        None => Value::Error(FormulaError::Na),
    }
}

fn single_code(values: &FuncAccumulator, to_whole: fn(f64) -> f64) -> Result<i64, FormulaError> {
    require_arity(values, 1, 1)?;
    excel_integer(to_whole(number_arg(values, 0, None)?))
}

/// CODE: the code page 1252 code of the first character, `?` (63) for a
/// character the page lacks (Excel 16.0: `CODE("€")` is 128, `CODE("😀")`
/// 63).
fn code(values: &FuncAccumulator) -> Value {
    first_character(values, |first| {
        let code = u32::from(first);
        let byte = match u8::try_from(code) {
            Ok(byte) if !(0x80..0xA0).contains(&byte) => byte,
            Ok(_) | Err(_) => WINDOWS_1252_HIGH
                .iter()
                .position(|&high| high == first)
                .and_then(|index| u8::try_from(index + 0x80).ok())
                .unwrap_or(UNMAPPED_CODE),
        };
        f64::from(byte)
    })
}

/// UNICODE: the code point of the first character.
fn code_point(values: &FuncAccumulator) -> Value {
    first_character(values, |first| f64::from(u32::from(first)))
}

fn first_character(values: &FuncAccumulator, number: impl FnOnce(char) -> f64) -> Value {
    if let Err(error) = require_arity(values, 1, 1) {
        return Value::Error(error);
    }
    match text_arg(values, 0, None) {
        Ok(text) => text
            .chars()
            .next()
            .map_or(Value::Error(FormulaError::Value), |first| {
                Value::number(number(first))
            }),
        Err(error) => Value::Error(error),
    }
}

fn proper(values: &FuncAccumulator) -> Value {
    unary_text(values, |text| {
        let mut begins_word = true;
        let mut output = String::new();
        output.try_reserve(text.len().min(MAX_TEXT_OUTPUT_BYTES))?;
        for character in text.chars() {
            if begins_word {
                checked_push_characters(&mut output, character.to_uppercase())?;
            } else {
                checked_push_characters(&mut output, character.to_lowercase())?;
            }
            begins_word = !character.is_alphabetic();
        }
        Ok(Value::text(output))
    })
}

fn number_value(values: &FuncAccumulator) -> Value {
    if let Err(error) = require_arity(values, 1, 3) {
        return Value::Error(error);
    }
    let text = match text_arg(values, 0, None) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let decimal_text = match text_arg(values, 1, Some(".")) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let group_text = match text_arg(values, 2, Some(",")) {
        Ok(value) => value,
        Err(error) => return Value::Error(error),
    };
    let Some(Separators { decimal, group }) = number_separators(&decimal_text, &group_text) else {
        return Value::Error(FormulaError::Value);
    };
    if text.trim().is_empty() {
        return Value::number(0.0);
    }
    match parse_number(&text, decimal, group, InnerSpaces::Ignore) {
        Err(FormulaError::Value) => typed_number(&text, decimal, group),
        parsed => parsed,
    }
    .map_or_else(Value::Error, Value::number)
}

fn typed_number(text: &str, decimal: char, group: Option<char>) -> Result<f64, FormulaError> {
    let (whole, fraction) = text.split_once(decimal).unwrap_or((text, ""));
    if group.is_some_and(|separator| fraction.contains(separator)) {
        return Err(FormulaError::Value);
    }

    let mut written: String = whole
        .chars()
        .filter(|&ch| !ch.is_whitespace() && Some(ch) != group)
        .collect();
    if text.contains(decimal) {
        written.push('.');
        written.extend(fraction.chars().filter(|ch| !ch.is_whitespace()));
    }

    read_number(&written).ok_or(FormulaError::Value)
}

struct Separators {
    decimal: char,
    group: Option<char>,
}

/// NUMBERVALUE's separators: one decimal character and at most one group
/// character, different from each other.
fn number_separators(decimal: &str, group: &str) -> Option<Separators> {
    let mut decimal_chars = decimal.chars();
    let decimal_separator = decimal_chars.next()?;
    let mut group_chars = group.chars();
    let group_separator = group_chars.next();
    let is_single = decimal_chars.next().is_none() && group_chars.next().is_none();
    (is_single && Some(decimal_separator) != group_separator).then_some(Separators {
        decimal: decimal_separator,
        group: group_separator,
    })
}

/// Whether spaces inside a number are skipped. NUMBERVALUE documents that it
/// ignores them, even in the middle of the text; VALUE and coercion do not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum InnerSpaces {
    Ignore,
    Reject,
}

/// Reads a number with the given separators and any trailing `%` signs. Group
/// separators may appear anywhere before the decimal separator.
pub(super) fn parse_number(
    text: &str,
    decimal: char,
    group: Option<char>,
    inner_spaces: InnerSpaces,
) -> Result<f64, FormulaError> {
    if text.len() > MAX_TEXT_OUTPUT_BYTES {
        return Err(FormulaError::Num);
    }

    let mut source = text.trim();
    let mut percent = 1.0;
    while let Some(prefix) = source.strip_suffix('%') {
        source = prefix.trim_end();
        percent *= 0.01;
    }

    let mut normalized = String::new();
    normalized.try_reserve(source.len())?;
    let mut decimal_seen = false;
    for character in source.chars() {
        if group == Some(character) {
            if decimal_seen {
                return Err(FormulaError::Value);
            }
            continue;
        }
        if character == decimal {
            if decimal_seen {
                return Err(FormulaError::Value);
            }
            decimal_seen = true;
            normalized.push('.');
        } else if !character.is_whitespace() {
            normalized.push(character);
        } else if inner_spaces == InnerSpaces::Reject {
            return Err(FormulaError::Value);
        } else {
            // A space inside the number, which this caller allows.
        }
    }
    let value = normalized
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or(FormulaError::Value)?;
    let result = value * percent;
    result
        .is_finite()
        .then_some(result)
        .ok_or(FormulaError::Num)
}
