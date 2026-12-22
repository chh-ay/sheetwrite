use std::io::{Read, Seek, Write};

use rustc_hash::FxHashMap;
use sheetwrite_base::CellPos;

use crate::convert::usize_from_u64;
use crate::error::{ChangeFault, Result};
use crate::package::relationships::relationships_part_name;
use crate::package::CONTENT_TYPES_ENTRY;
use crate::sheet::changed_cells::{change_cells, CellChange, ChangedSheet};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;
use crate::zip::rewriter::PartChange;

use super::{related_part, WorkbookReader};

const SIGNATURE_FOLDER: &str = "_xmlsignatures/";

/// New cells for one sheet.
#[derive(Debug, Clone, Copy)]
pub struct SheetChanges<'a> {
    /// Its place in [`WorkbookReader::sheets`].
    pub sheet: usize,
    /// By row and then by column, one for a cell.
    pub cells: &'a [CellChange<'a>],
}

impl<F: Read + Seek> WorkbookReader<F> {
    /// Writes the file again with other cells. A part without a change is copied byte for byte, so
    /// charts, macros and what this crate doesn't know stay as they are. Results that depend on a
    /// changed cell need a change of their own.
    ///
    /// `move_formula` gives a formula of the first cell as it reads in the second. It is needed
    /// when the cell with the text of a shared formula changes.
    ///
    /// Copies kept elsewhere, such as the cells that a pivot table has read, become old.
    pub fn write_changed<W: Write>(
        &mut self,
        changes: &[SheetChanges<'_>],
        mut move_formula: impl FnMut(&str, CellPos, CellPos) -> String,
        output: W,
    ) -> Result<W> {
        let mut is_signature = self.package.part_names();
        if is_signature.any(|name| name.starts_with(SIGNATURE_FOLDER)) {
            return Err(ChangeFault::Signed.into());
        }
        drop(is_signature);

        let mut parts = FxHashMap::default();
        let mut has_other_formulas = false;
        for change in changes.iter().filter(|change| !change.cells.is_empty()) {
            let sheet = self.sheets.get(change.sheet);
            let part = sheet
                .and_then(|listed| listed.part.clone())
                .ok_or(ChangeFault::NoPlaceForCells)?;

            let old = self.package.text(&part)?;
            let ChangedSheet {
                xml,
                has_other_formulas: has_others,
            } = change_cells(&old, &part, change.cells, &mut move_formula)?;
            has_other_formulas |= has_others;
            parts.insert(
                part.to_ascii_lowercase(),
                PartChange::Replace(xml.into_bytes()),
            );
        }

        if has_other_formulas {
            self.remove_calculation_chain(&mut parts)?;
        }

        self.package.write_with(&parts, output)
    }

    /// Excel's list of the cells with formulas. It repairs a file whose list names another cell,
    /// and makes the list again when there is none.
    fn remove_calculation_chain(
        &mut self,
        parts: &mut FxHashMap<String, PartChange>,
    ) -> Result<()> {
        let relationships = self.package.relationships(&self.main_part)?;
        let Some(chain) = related_part(&relationships, "calcChain") else {
            return Ok(());
        };

        let chain_name = format!("/{chain}");
        let types = self.package.text(CONTENT_TYPES_ENTRY)?;
        let other_types = without_elements(&types, |tag| {
            let part = tag.attribute(b"PartName");
            part.is_some_and(|name| name.decode().eq_ignore_ascii_case(&chain_name))
        })?;

        let relationships_part = relationships_part_name(&self.main_part);
        let written = self.package.text(&relationships_part)?;
        let other_relationships = without_elements(&written, |tag| {
            let kind = tag.attribute(b"Type");
            kind.is_some_and(|uri| uri.decode().ends_with("/calcChain"))
        })?;

        parts.insert(chain.to_ascii_lowercase(), PartChange::Remove);
        for (name, xml) in [
            (CONTENT_TYPES_ENTRY, other_types),
            (&relationships_part, other_relationships),
        ] {
            parts.insert(
                name.to_ascii_lowercase(),
                PartChange::Replace(xml.into_bytes()),
            );
        }

        Ok(())
    }
}

/// Copies `xml` without the elements whose start tag is `unwanted`.
fn without_elements(xml: &str, unwanted: impl Fn(StartTag<'_>) -> bool) -> Result<String> {
    let mut reader = XmlReader::new(xml.as_bytes(), "");
    let mut kept = String::with_capacity(xml.len());
    let mut copied_end = 0;

    loop {
        match reader.next_token()? {
            Token::Start(tag) if unwanted(tag) => {
                let byte_count = tag.byte_count();
                let start = usize_from_u64(reader.offset()) - byte_count;
                reader.skip_element()?;
                kept.push_str(&xml[copied_end..start]);
                copied_end = usize_from_u64(reader.offset());
            }
            Token::Finish => {
                kept.push_str(&xml[copied_end..]);
                return Ok(kept);
            }
            Token::Start(_) | Token::End | Token::Text(_) => {}
        }
    }
}

#[cfg(test)]
mod tests;
