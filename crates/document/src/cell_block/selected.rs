//! A block made of some cells of another one.

use std::collections::BTreeMap;

use sheetwrite_base::number_conversion::usize_from_u32;
use sheetwrite_base::CellKind;

use super::builder::BlockError;
use super::texts::Texts;
use super::{
    position_in, BlockData, BlockKind, BlockSize, CellBlock, CellOffset, Content, FilledResults,
    FormulaCell, Stored,
};

/// Gives the new text of a formula. The number says at which of the selected places it is.
type FormulaAfter<'f> = dyn FnMut(usize, &str) -> String + 'f;

/// Copies cells of one block into the lists of another.
struct Copied<'c> {
    from: &'c Content,
    to: Content,
    /// Texts of `from` that `to` has already, by their index.
    known_texts: BTreeMap<u64, u32>,
}

impl CellBlock {
    /// The cells of this block at `places`, which fill a block of `size` down one
    /// column after the other. `formula_after` gives the new text of each formula.
    pub(crate) fn selected(
        &self,
        size: BlockSize,
        places: &[CellOffset],
        formula_after: &mut FormulaAfter<'_>,
    ) -> Result<Self, BlockError> {
        if size.cell_count().map(usize_from_u32) != Some(places.len()) {
            return Err(BlockError::OutsideBlock);
        }

        let positions = places
            .iter()
            .map(|&place| position_in(self.size, place).ok_or(BlockError::OutsideBlock))
            .collect::<Result<Vec<_>, _>>()?;
        let styles_of = |styles: &[u32]| {
            let selected = positions.iter().map(|&at| styles.get(at).copied());
            selected.collect::<Option<Vec<_>>>()
        };

        let data = match &self.data {
            BlockData::Content(content) => {
                BlockData::Content(content.selected(&positions, formula_after)?)
            }
            BlockData::Styles(styles) => {
                BlockData::Styles(styles_of(styles).ok_or(BlockError::OutsideBlock)?)
            }
            BlockData::Both(content, styles) => BlockData::Both(
                content.selected(&positions, formula_after)?,
                styles_of(styles).ok_or(BlockError::OutsideBlock)?,
            ),
        };

        Ok(Self { size, data })
    }
}

impl Content {
    /// Takes along only the texts that the cells at `positions` name.
    pub(super) fn selected(
        &self,
        positions: &[usize],
        formula_after: &mut FormulaAfter<'_>,
    ) -> Result<Self, BlockError> {
        let mut copied = Copied {
            from: self,
            to: Self {
                kinds: Vec::with_capacity(positions.len()),
                payloads: Vec::with_capacity(positions.len()),
                texts: Texts::default(),
                formulas: Vec::new(),
                filled: BTreeMap::new(),
            },
            known_texts: BTreeMap::new(),
        };

        for (number, &at) in positions.iter().enumerate() {
            let (Some(&kind), Some(&payload)) = (self.kinds.get(at), self.payloads.get(at)) else {
                return Err(BlockError::OutsideBlock);
            };

            let stored = Stored { kind, payload };
            let after = if kind == BlockKind::Loaded(CellKind::Formula) {
                copied.formula(stored, &mut |text| formula_after(number, text))?
            } else {
                copied.value(stored)?
            };
            copied.to.kinds.push(after.kind);
            copied.to.payloads.push(after.payload);
        }

        Ok(copied.to)
    }
}

impl Copied<'_> {
    fn value(&mut self, stored: Stored) -> Result<Stored, BlockError> {
        if stored.kind != BlockKind::Loaded(CellKind::String) {
            return Ok(stored);
        }

        let index = if let Some(&known) = self.known_texts.get(&stored.payload) {
            known
        } else {
            let from = u32::try_from(stored.payload).ok();
            let text = from.and_then(|index| self.from.texts.get(index));
            let new = self.add_text(text.ok_or(BlockError::InvalidContent)?)?;
            self.known_texts.insert(stored.payload, new);
            new
        };
        Ok(Stored {
            payload: u64::from(index),
            ..stored
        })
    }

    fn formula(
        &mut self,
        stored: Stored,
        formula_after: &mut dyn FnMut(&str) -> String,
    ) -> Result<Stored, BlockError> {
        let from = u32::try_from(stored.payload).map_err(|_| BlockError::InvalidContent)?;
        let found = self.from.formulas.get(usize_from_u32(from));
        let before = *found.ok_or(BlockError::InvalidContent)?;
        let text = self.from.texts.get(before.text);
        let text_after = formula_after(text.ok_or(BlockError::InvalidContent)?);

        let after = FormulaCell {
            text: self.add_text(&text_after)?,
            saved: before.saved.map(|saved| self.value(saved)).transpose()?,
            ..before
        };
        let index = u32::try_from(self.to.formulas.len()).map_err(|_| BlockError::TooLarge)?;
        self.to.formulas.push(after);
        if let Some(filled) = self.from.filled.get(&from) {
            let results = filled.iter().map(|result| self.value(result));
            let copied: FilledResults = results.collect::<Result<_, _>>()?;
            self.to.filled.insert(index, copied);
        }
        Ok(Stored {
            payload: index.into(),
            ..stored
        })
    }

    fn add_text(&mut self, text: &str) -> Result<u32, BlockError> {
        self.to.texts.push(text).ok_or(BlockError::TooLarge)
    }
}
