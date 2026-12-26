//! Which sheets the formulas in a frame name. Nobody can move the references in there, so the frame
//! is out of date when cells of such a sheet move.

use std::collections::BTreeSet;

use rustc_hash::FxHashMap;
use sheetwrite_base::sheet_name_key;
use sheetwrite_document::{
    NamedSheets, SealedFrame, SealedLink, SealedPiece, SealedTarget, SheetId,
};

use crate::address::parse_area;
use crate::error::Result;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// The text that a shape shows, the cell that a control writes to, and the entries of a list box.
const FORMULA_ATTRIBUTES: [&[u8]; 3] = [b"textlink", b"fmlaLink", b"fmlaRange"];

/// The sheets of the file, and which of them has the drawing.
#[derive(Clone, Copy)]
pub(crate) struct SheetNames<'s> {
    /// By the keys of the names.
    pub(crate) places: &'s FxHashMap<String, usize>,
    pub(crate) ids: &'s [SheetId],
    pub(crate) own: usize,
}

#[derive(Default)]
pub(super) struct FoundSheets {
    found: BTreeSet<SheetId>,
    may_be_any: bool,
}

impl FoundSheets {
    pub(super) fn add_xml(&mut self, xml: &[u8], part: &str, sheets: SheetNames<'_>) -> Result<()> {
        let mut reader = XmlReader::new(xml, part);
        // Of the open element, if it is one for a formula.
        let mut formula: Option<String> = None;
        loop {
            match reader.next_token()? {
                Token::Start(tag) => {
                    formula = (tag.local_name() == b"f").then(String::new);
                    self.add_attributes(tag, sheets);
                }
                Token::Text(text) => {
                    formula = formula.map(|open| open + &text.decode());
                }
                Token::End => self.add_formula(&formula.take().unwrap_or_default(), sheets),
                Token::Finish => return Ok(()),
            }
        }
    }

    fn add_attributes(&mut self, tag: StartTag<'_>, sheets: SheetNames<'_>) {
        for attribute in tag.attributes() {
            if FORMULA_ATTRIBUTES.contains(&attribute.name) {
                self.add_formula(&attribute.value.decode(), sheets);
            }
        }
    }

    /// A link to a place in the workbook, as on a shape that somebody can click.
    pub(super) fn add_places(&mut self, links: &[SealedLink], sheets: SheetNames<'_>) {
        for link in links {
            if let SealedTarget::Place(place) = &link.target {
                self.add_formula(place.as_str(), sheets);
            }
        }
    }

    fn add_formula(&mut self, formula: &str, sheets: SheetNames<'_>) {
        for reference in references(formula) {
            match reference.rsplit_once('!') {
                Some((sheet, _)) => self.add_sheet(sheet, sheets),
                None if parse_area(without_dollars(reference).as_bytes()).is_some() => {
                    self.found.extend(sheets.ids.get(sheets.own).cloned());
                }
                // A defined name, or a function: it can lead anywhere.
                None => self.may_be_any = true,
            }
        }
    }

    fn add_sheet(&mut self, written: &str, sheets: SheetNames<'_>) {
        let unquoted = written
            .strip_prefix('\'')
            .and_then(|rest| rest.strip_suffix('\''));
        let name = unquoted.map_or_else(|| written.to_owned(), |text| text.replace("''", "'"));

        // `[0]` is this workbook, and any other number a linked one.
        if let Some(after) = name.strip_prefix('[') {
            self.may_be_any |= after.starts_with("0]");
            return;
        }
        // From one sheet to another, with all between them.
        if name.contains(':') {
            self.may_be_any = true;
            return;
        }

        let place = sheets.places.get(&sheet_name_key(&name));
        self.found
            .extend(place.and_then(|index| sheets.ids.get(*index)).cloned());
    }

    /// Too many sheets count as all.
    pub(super) fn into_frame(self, piece: SealedPiece) -> SealedFrame {
        let named = NamedSheets::new(self.found.into_iter().collect());
        SealedFrame {
            piece,
            may_name_any_sheet: self.may_be_any || named.is_none(),
            named_sheets: named.unwrap_or_default(),
        }
    }
}

fn without_dollars(reference: &str) -> String {
    reference.replace('$', "")
}

/// The pieces between brackets, commas and spaces that stand outside of quotes.
fn references(formula: &str) -> impl Iterator<Item = &str> {
    let mut is_quoted = false;
    let pieces = formula.split(move |letter| {
        is_quoted ^= letter == '\'';
        !is_quoted && matches!(letter, '=' | '(' | ')' | ',' | ' ')
    });
    pieces.filter(|piece| !piece.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{FoundSheets, SheetNames};
    use sheetwrite_base::sheet_name_key;
    use sheetwrite_document::SheetId;

    #[test]
    fn a_formula_names_the_sheets_that_it_reads() {
        let names = [("Own", 0), ("It's data", 1), ("Other", 2)];
        let places = names.map(|(name, place)| (sheet_name_key(name), place));
        let ids = ["own", "data", "other"].map(|id| SheetId::new(id).unwrap());
        let sheets = SheetNames {
            places: &places.into_iter().collect(),
            ids: &ids,
            own: 0,
        };

        for (formula, expected, may_be_any) in [
            ("", vec![], false),
            ("$A$2", vec!["own"], false),
            ("'It''s data'!$A$2", vec!["data"], false),
            (
                "(OTHER!$A$1:$A$3,'It''s data'!B2)",
                vec!["data", "other"],
                false,
            ),
            ("Gone!A1", vec![], false),
            ("[1]Other!A1", vec![], false),
            ("[0]!Rates", vec![], true),
            ("Rates", vec![], true),
            ("Own:Other!A1", vec![], true),
        ] {
            let mut found = FoundSheets::default();
            found.add_formula(formula, sheets);

            let named: Vec<_> = found.found.iter().map(SheetId::as_str).collect();
            assert_eq!(
                (named, found.may_be_any),
                (expected, may_be_any),
                "{formula}"
            );
        }
    }
}
