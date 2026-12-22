use std::hash::{BuildHasher, BuildHasherDefault};
use std::io::Write;

use rustc_hash::{FxHashMap, FxHasher};
use sheetwrite_base::number_conversion::{u32_from_usize, usize_from_u32};

use super::{root, BUFFER_BYTES};
use crate::error::Result;
use crate::escaped_text::push_cell_text;
use crate::package::NewPart;

/// The texts of a new workbook, each kept once.
#[derive(Default)]
pub(super) struct NewSharedStrings {
    text: String,
    /// Where each text ends; it starts where the one before ends.
    ends: Vec<usize>,
    /// The last text with this hash.
    places: FxHashMap<u64, u32>,
    /// For each text, the one before it with the same hash.
    earlier: Vec<Option<u32>>,
}

impl NewSharedStrings {
    pub(super) fn index_of(&mut self, text: &str) -> u32 {
        let hash = BuildHasherDefault::<FxHasher>::default().hash_one(text);
        let last = self.places.get(&hash).copied();
        let mut candidate = last;
        while let Some(index) = candidate {
            if self.get(usize_from_u32(index)) == text {
                return index;
            }

            candidate = self.earlier[usize_from_u32(index)];
        }

        let index = u32_from_usize(self.ends.len());
        self.text.push_str(text);
        self.ends.push(self.text.len());
        self.earlier.push(last);
        self.places.insert(hash, index);
        index
    }

    pub(super) const fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    pub(super) fn write<W: Write>(&self, part: &mut NewPart<W>) -> Result<()> {
        let mut xml = root("sst");
        for index in 0..self.ends.len() {
            if xml.len() >= BUFFER_BYTES {
                part.write(xml.as_bytes())?;
                xml.clear();
            }

            let text = self.get(index);
            let is_trimmed = text.trim() == text && !text.contains('\n');
            xml.push_str(if is_trimmed {
                "<si><t>"
            } else {
                "<si><t xml:space=\"preserve\">"
            });
            push_cell_text(&mut xml, text);
            xml.push_str("</t></si>");
        }

        xml.push_str("</sst>");
        part.write(xml.as_bytes())
    }

    fn get(&self, index: usize) -> &str {
        let start = index.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.text[start..self.ends[index]]
    }
}
