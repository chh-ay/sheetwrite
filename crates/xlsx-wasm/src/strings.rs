//! The shared strings table, read in the module and handed over at once.

use std::mem;

use sheetwrite_xlsx::{ProblemCode, SharedStrings};
use wasm_bindgen::prelude::wasm_bindgen;

use crate::convert::{u32_from_usize, usize_from_u32};
use crate::{part_input, reader_limits, utf16_units, ReadFailure};

/// Bits of [`StringTable::problems`].
const RICH_TEXT: u32 = 1;
const PHONETIC_TEXT: u32 = 2;

/// A shared strings table as JavaScript takes it: every string back to back
/// in one text, and where each ends in UTF-16 code units, so the host decodes
/// once and slices.
#[wasm_bindgen]
#[derive(Debug)]
pub struct StringTable {
    text: String,
    ends: Vec<u32>,
    problems: u32,
}

#[wasm_bindgen]
impl StringTable {
    /// Every string, back to back.
    #[wasm_bindgen(js_name = takeText)]
    pub fn take_text(&mut self) -> String {
        mem::take(&mut self.text)
    }

    /// Where each string ends in the text, in UTF-16 code units.
    #[wasm_bindgen(js_name = takeEnds)]
    pub fn take_ends(&mut self) -> Vec<u32> {
        mem::take(&mut self.ends)
    }

    /// What the table did not keep as the file had it: 1 when rich text was
    /// flattened, 2 when phonetic guides were left out, or both.
    #[wasm_bindgen(getter)]
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "wasm-bindgen exports no `const fn`"
    )]
    pub fn problems(&self) -> u32 {
        self.problems
    }
}

/// Reads the shared strings part whose compressed bytes are `data`, as the
/// host's ZIP directory describes it in `entry` (method, CRC-32, inflated
/// size), within `limits`; `part` names it in errors.
///
/// # Errors
///
/// The reader's failure when the part cannot be inflated or read, or holds
/// more strings than the limit.
#[wasm_bindgen(js_name = readSharedStrings)]
pub fn read_shared_strings(
    data: Box<[u8]>,
    entry: &[u32],
    part: &str,
    limits: &[u32],
) -> Result<StringTable, ReadFailure> {
    let mut strings = SharedStrings::read(part_input(data, entry), part, &reader_limits(limits))?;
    let problems = strings
        .take_problems()
        .iter()
        .fold(0, |bits, problem| match problem.code {
            ProblemCode::RichTextFlattened => bits | RICH_TEXT,
            ProblemCode::PhoneticTextDropped => bits | PHONETIC_TEXT,
        });
    let text = strings.text();
    let ends = if text.is_ascii() {
        strings.ends().to_vec()
    } else {
        utf16_ends(text, strings.ends())
    };
    Ok(StringTable {
        text: text.to_owned(),
        ends,
        problems,
    })
}

/// The UTF-16 end of each string whose UTF-8 ends in `text` are `byte_ends`.
fn utf16_ends(text: &str, byte_ends: &[u32]) -> Vec<u32> {
    let mut ends = Vec::with_capacity(byte_ends.len());
    let (mut start, mut units) = (0, 0);
    for &byte_end in byte_ends {
        let end = usize_from_u32(byte_end);
        units += text.get(start..end).map_or(0, utf16_units);
        ends.push(u32_from_usize(units));
        start = end;
    }
    ends
}
