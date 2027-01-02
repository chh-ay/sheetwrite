use rustc_hash::FxHashMap;

use crate::types::CellKey;

/// How a file's program gets the result of a formula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Calculation {
    /// It reads another file's cells, or a server or program, and only its saved result is there.
    Outside,
    /// It takes one value of a range where a value is asked for. Its text has no `@` there yet.
    OldStyle,
    /// It calculates over whole ranges.
    WholeRanges,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    Own {
        start: usize,
        length: usize,
        calculation: Calculation,
        /// The group whose other cells copy it.
        group: Option<u32>,
    },
    /// The formula of a group as if it had been copied from the group's first cell.
    Copied { group: u32 },
    /// A copy that comes before the first cell of its group, so nothing says what it copies.
    Missing,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct UnreadFormula {
    pub(crate) at: CellKey,
    pub(crate) source: Source,
    /// Others can still copy the text of one that was taken out.
    pub(crate) is_removed: bool,
}

/// The formulas of a sheet as text. They wait for the sheets, names and tables of the workbook.
/// Their cells hold the saved results, so a formula that can't be read is a plain value already.
#[derive(Debug, Default)]
pub(crate) struct UnreadFormulas {
    /// In the editor's spelling, each with its `=`, one after the other.
    texts: String,
    formulas: Vec<UnreadFormula>,
    first_cells: FxHashMap<u32, CellKey>,
    fills_more_cells: bool,
}

impl UnreadFormulas {
    /// `text` has no `=`.
    pub(crate) fn push(&mut self, at: CellKey, text: &str, calculation: Calculation) {
        self.push_own(at, text, calculation, None);
    }

    fn push_own(&mut self, at: CellKey, text: &str, calculation: Calculation, group: Option<u32>) {
        let start = self.texts.len();
        self.texts.push('=');
        self.texts.push_str(text);
        let source = Source::Own {
            start,
            length: self.texts.len() - start,
            calculation,
            group,
        };
        self.add(at, source);
    }

    /// The same for the first cell of a group, whose formula the others copy.
    pub(crate) fn push_first(
        &mut self,
        group: u32,
        at: CellKey,
        text: &str,
        calculation: Calculation,
    ) {
        self.first_cells.insert(group, at);
        self.push_own(at, text, calculation, Some(group));
    }

    pub(crate) fn push_copy(&mut self, group: u32, at: CellKey) {
        let source = if self.has_group(group) {
            Source::Copied { group }
        } else {
            Source::Missing
        };
        self.add(at, source);
    }

    fn add(&mut self, at: CellKey, source: Source) {
        self.formulas.push(UnreadFormula {
            at,
            source,
            is_removed: false,
        });
    }

    pub(crate) fn has_group(&self, group: u32) -> bool {
        self.first_cells.contains_key(&group)
    }

    /// One of the formulas fills other cells too. What they show isn't saved with them.
    pub(crate) const fn note_filled_cells(&mut self) {
        self.fills_more_cells = true;
    }

    pub(super) const fn fills_more_cells(&self) -> bool {
        self.fills_more_cells
    }

    /// Row by row, which [`Self::has`] and [`Self::remove`] need.
    pub(crate) fn sort(&mut self) {
        if !self.formulas.is_sorted_by_key(|formula| formula.at) {
            self.formulas.sort_by_key(|formula| formula.at);
        }
    }

    pub(crate) fn place_of(&self, at: CellKey) -> Option<usize> {
        self.formulas
            .binary_search_by_key(&at, |formula| formula.at)
            .ok()
    }

    pub(crate) fn has(&self, at: CellKey) -> bool {
        self.place_of(at)
            .is_some_and(|place| !self.formulas[place].is_removed)
    }

    /// Returns whether the cell had a formula.
    pub(crate) fn remove(&mut self, at: CellKey) -> bool {
        self.place_of(at)
            .is_some_and(|place| !std::mem::replace(&mut self.formulas[place].is_removed, true))
    }

    pub(crate) fn formulas(&self) -> &[UnreadFormula] {
        &self.formulas
    }

    pub(crate) fn text(&self, start: usize, length: usize) -> &str {
        &self.texts[start..start + length]
    }

    /// Those of the formulas that have one of their own.
    pub(crate) fn texts(&self) -> impl Iterator<Item = &str> {
        self.formulas
            .iter()
            .filter_map(|formula| match formula.source {
                Source::Own { start, length, .. } => Some(self.text(start, length)),
                Source::Copied { .. } | Source::Missing => None,
            })
    }

    pub(crate) fn first_cell(&self, group: u32) -> Option<CellKey> {
        self.first_cells.get(&group).copied()
    }
}
