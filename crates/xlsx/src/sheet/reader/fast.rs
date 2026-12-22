//! A cell in the shape spreadsheet applications write: `<c>` with plain
//! attributes, then an optional `<f>` and an optional `<v>` of plain text,
//! with nothing between them. Read straight from its bytes it costs one
//! pass instead of five tokens. Anything else (a reference, white space
//! between elements, an inline string, a prefix, a value or an attribute
//! that does not read) is left to the tokenizer, which then reads and
//! refuses it as always.

use super::{
    parse_cell, parse_cell_type, parse_index, parse_range, parse_scalar, xml_true, CellType, Emit,
    Pending, SheetReader,
};
use crate::convert::u64_from_usize;
use crate::io::Input;
use crate::reference::CellAddress;
use crate::sheet::FormulaKind;
use crate::xml::reader::ElementsShape;
use crate::xml::text::decode_escapes;

/// Attributes of `<c>` and `<f>` the reader uses, in slot order.
const CELL_ATTRIBUTES: [&[u8]; 5] = [b"r", b"s", b"t", b"cm", b"vm"];
const FORMULA_ATTRIBUTES: [&[u8]; 4] = [b"t", b"ref", b"si", b"ca"];

/// A byte range of the bytes the scan read.
type Bytes = (usize, usize);

/// What one pass over a plain cell found, as byte ranges of the scanned bytes.
struct PlainCell {
    /// Bytes the cell takes, end tag included.
    length: usize,
    /// Elements it holds, itself included.
    elements: u64,
    self_closing: bool,
    attributes: [Option<Bytes>; 5],
    formula: Option<PlainFormula>,
    value: Option<Bytes>,
    tally: Tally,
}

/// What the limits read, counted as the scan goes.
#[derive(Default)]
struct Tally {
    /// The most attributes of one element.
    attributes: usize,
    /// The longest attribute value or text.
    text_bytes: usize,
}

struct PlainFormula {
    attributes: [Option<Bytes>; 4],
    /// The formula's text; none for `<f/>`.
    text: Option<Bytes>,
}

impl PlainCell {
    /// Elements opened below the open ones while the cell is read.
    const fn depth(&self) -> usize {
        if self.self_closing {
            0
        } else if self.elements > 1 {
            2
        } else {
            1
        }
    }

    /// What the tokenizer's limits would read of the cell.
    fn shape(&self) -> ElementsShape {
        ElementsShape {
            elements: self.elements,
            depth: self.depth(),
            attributes: self.tally.attributes,
            text_bytes: u64_from_usize(self.tally.text_bytes),
        }
    }
}

/// White space XML allows between attributes, in ASCII.
const fn is_tag_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
}

/// The attributes of the tag whose name ends at `index`, into the slots of
/// `names`; gives where the tag ends and whether it closes its element.
/// `None` for anything but plain attributes of those names, each once.
fn plain_attributes(
    bytes: &[u8],
    mut index: usize,
    names: &[&[u8]],
    slots: &mut [Option<Bytes>],
    tally: &mut Tally,
) -> Option<(usize, bool)> {
    let mut count = 0;
    loop {
        while is_tag_space(*bytes.get(index)?) {
            index += 1;
        }
        tally.attributes = tally.attributes.max(count);
        match bytes.get(index)? {
            b'>' => return Some((index + 1, false)),
            b'/' => return (*bytes.get(index + 1)? == b'>').then_some((index + 2, true)),
            _ => {}
        }
        let name_end = index + bytes.get(index..)?.iter().position(|byte| *byte == b'=')?;
        let name = &bytes[index..name_end];
        // Names are one to three bytes: comparing them inline beats a call to memcmp.
        let slot = names.iter().position(|known| {
            known.len() == name.len() && known.iter().zip(name).all(|(left, right)| left == right)
        })?;
        let quote = *bytes.get(name_end + 1)?;
        if quote != b'"' && quote != b'\'' {
            return None;
        }
        let start = name_end + 2;
        let length = bytes.get(start..)?.iter().position(|byte| *byte == quote)?;
        let value = &bytes[start..start + length];
        let place = slots.get_mut(slot)?;
        if place.is_some() || value.iter().any(|byte| matches!(byte, b'<' | b'&')) {
            return None;
        }
        *place = Some((start, start + length));
        count += 1;
        tally.text_bytes = tally.text_bytes.max(length);
        index = start + length + 1;
    }
}

/// Plain text from `start` up to the next `<`, which must open `end_tag`;
/// gives the text and where the end tag ends. A reference, or a carriage
/// return that the decoder rewrites, makes the text not plain.
fn plain_text(
    bytes: &[u8],
    start: usize,
    end_tag: &[u8],
    tally: &mut Tally,
) -> Option<(Bytes, usize)> {
    let length = bytes.get(start..)?.iter().position(|byte| *byte == b'<')?;
    tally.text_bytes = tally.text_bytes.max(length);
    let end = start + length;
    if bytes[start..end]
        .iter()
        .any(|byte| matches!(byte, b'&' | b'\r'))
    {
        return None;
    }
    let after = end + end_tag.len();
    bytes
        .get(end..after)
        .filter(|tag| *tag == end_tag)
        .map(|_| ((start, end), after))
}

/// Whether the tag at `index` is named `name`: `name` and then white space, `>` or `/`.
fn opens(bytes: &[u8], index: usize, name: &[u8]) -> bool {
    let after = index + name.len();
    bytes.get(index..after) == Some(name)
        && bytes
            .get(after)
            .is_some_and(|byte| matches!(byte, b'>' | b'/') || is_tag_space(*byte))
}

/// The `<f>` at `index`, and where it ends.
fn plain_formula(bytes: &[u8], index: usize, tally: &mut Tally) -> Option<(PlainFormula, usize)> {
    let mut formula = PlainFormula {
        attributes: [None; 4],
        text: None,
    };
    let (after_tag, self_closing) = plain_attributes(
        bytes,
        index + 2,
        &FORMULA_ATTRIBUTES,
        &mut formula.attributes,
        tally,
    )?;
    if self_closing {
        return Some((formula, after_tag));
    }
    let (text, end) = plain_text(bytes, after_tag, b"</f>", tally)?;
    formula.text = Some(text);
    Some((formula, end))
}

/// The plain cell at the front of `bytes`, if it is one and ends in them.
fn plain_cell(bytes: &[u8]) -> Option<PlainCell> {
    if !opens(bytes, 0, b"<c") {
        return None;
    }
    let mut cell = PlainCell {
        length: 0,
        elements: 1,
        self_closing: false,
        attributes: [None; 5],
        formula: None,
        value: None,
        tally: Tally::default(),
    };
    let (mut index, self_closing) = plain_attributes(
        bytes,
        2,
        &CELL_ATTRIBUTES,
        &mut cell.attributes,
        &mut cell.tally,
    )?;
    cell.self_closing = self_closing;
    if !self_closing {
        if opens(bytes, index, b"<f") {
            let (formula, end) = plain_formula(bytes, index, &mut cell.tally)?;
            cell.formula = Some(formula);
            cell.elements += 1;
            index = end;
        }
        if bytes.get(index..)?.starts_with(b"<v>") {
            let (text, end) = plain_text(bytes, index + 3, b"</v>", &mut cell.tally)?;
            cell.value = Some(text);
            cell.elements += 1;
            index = end;
        }
        index += bytes.get(index..)?.starts_with(b"</c>").then_some(4)?;
    }
    cell.length = index;
    Some(cell)
}

/// The kind an `<f>` names with its `t`; a shared formula needs a readable `si`.
fn formula_kind_of(kind: Option<&[u8]>, shared_index: Option<&[u8]>) -> Option<FormulaKind> {
    Some(match kind {
        None | Some(b"normal") => FormulaKind::Normal,
        Some(b"array") => FormulaKind::Array,
        Some(b"shared") => FormulaKind::Shared(parse_index(shared_index?)?),
        Some(b"dataTable") => FormulaKind::DataTable,
        Some(_) => FormulaKind::Unknown,
    })
}

/// `text`, which lies between ASCII markup in bytes checked to be UTF-8.
fn plain_str(text: &[u8]) -> Option<&str> {
    std::str::from_utf8(text).ok()
}

impl<I: Input> SheetReader<I> {
    /// Reads the cell at the reader's place when it is a plain cell that
    /// reads without a fault, and gives its event; `None`, having read
    /// nothing, for every other cell, which the tokenizer then reads.
    pub(super) fn plain_cell(&mut self) -> Option<Emit> {
        let unread = self.xml.unread_checked()?;
        let found = plain_cell(unread)?;
        if !self.xml.admits(found.shape()) || self.cells_left == 0 {
            return None;
        }
        let bytes = |range: Option<Bytes>| range.map(|(start, end)| &unread[start..end]);
        let [reference, style, kind, cell_metadata, value_metadata] = found.attributes.map(bytes);
        let mut pending = Pending::new(CellAddress {
            row: self.row.index,
            column: self.next_column,
        });
        if let Some(text) = reference {
            pending.address = parse_cell(text)?;
        }
        if let Some(text) = style {
            pending.style = Some(parse_index(text)?);
        }
        pending.kind = kind.map_or(CellType::Number, parse_cell_type);
        pending.cell_metadata = cell_metadata.and_then(parse_index).unwrap_or(0);
        pending.value_metadata = value_metadata.and_then(parse_index).unwrap_or(0);
        let inherits_unreadable = pending.style.is_none() && self.row_style_unreadable;
        let refused = pending.address.row != self.row.index
            || pending.address.column >= self.columns_max
            || inherits_unreadable
            || pending.kind == CellType::InlineString;
        if refused {
            return None;
        }
        if let Some(formula) = &found.formula {
            let [formula_kind, range, shared_index, always] = formula.attributes.map(bytes);
            pending.has_formula = true;
            pending.formula_kind = formula_kind_of(formula_kind, shared_index)?;
            pending.formula_range = range.and_then(parse_range);
            pending.formula_always = always.is_some_and(xml_true);
        }
        let value = bytes(found.value);
        if pending.scalar() {
            // A scalar that does not read takes the tokenizer's path, which judges it.
            match value {
                // `<v></v>` gives the tokenizer no text at all, which it reads as no value.
                Some([]) => return None,
                Some(text) if parse_scalar(text, &mut pending) => pending.has_value = true,
                Some(_) => return None,
                None if pending.kind == CellType::SharedString && !pending.has_formula => {
                    return None;
                }
                None => {}
            }
            // Any text but `1` and `true`, none included, is false.
            pending.has_value |= pending.kind == CellType::Boolean;
        } else {
            // Text, an error and a date read a missing `<v>` as empty text.
            pending.has_value = true;
            self.value_text.clear();
            self.value_text
                .push_str(plain_str(value.unwrap_or_default())?);
        }
        let formula_text = found
            .formula
            .as_ref()
            .and_then(|formula| bytes(formula.text));
        self.formula_text.clear();
        self.formula_text
            .push_str(plain_str(formula_text.unwrap_or_default())?);
        self.xml.take_elements(found.length, found.elements);
        self.take_plain_cell(pending);
        Some(Emit::Cell)
    }

    /// Makes `pending`, read from the bytes just taken, the reader's cell.
    fn take_plain_cell(&mut self, pending: Pending) {
        self.cells_left -= 1;
        self.next_column = pending.address.column + 1;
        if pending.kind == CellType::Text {
            decode_escapes(&mut self.value_text, 0);
        }
        decode_escapes(&mut self.formula_text, 0);
        self.pending = pending;
    }
}
