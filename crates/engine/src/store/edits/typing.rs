//! What a typed text and a new format make of cells, by what each of them shows.

use std::borrow::Cow;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::{Area, CellPos, Col};
use sheetwrite_document::{
    BlockError, BlockParts, BroughtStyles, CellBlockBuilder, CellInput, CellOffset, ChangeRefusal,
    EntryNote, FormatCode, NoTyping, NumberFormat, ReadTexts, SheetArea, SheetId, Style, StyleId,
    StyleRuns, TypedCells, UnreadTexts,
};

use crate::eval::text_entry::{takes_entry_format, ReadText, TextSource, TypedInput};
use crate::store::cell_look::AlikeCells;
use crate::store::CellStore;

/// The cell that a pasted text lands in.
struct PastedInto<'s> {
    sheet_id: &'s SheetId,
    at: CellPos,
    shown: StyleId,
    is_header: bool,
    brought: Option<StyleId>,
    /// The style that came along is written. Otherwise it says only how the text is read.
    is_written: bool,
}

/// What a pasted text makes, and the style that it needs besides the one that came along.
struct ReadCell<'c> {
    input: CellInput<'c>,
    style: Option<u32>,
    note: Option<EntryNote>,
}

/// Cells with a note down each column, one after the other.
#[derive(Default)]
struct NotedCells(Vec<(Area, EntryNote)>);

impl NotedCells {
    fn add(&mut self, cell: CellPos, found: Option<EntryNote>) {
        let Some(note) = found else {
            return;
        };
        let above = self.0.last().filter(|(area, own)| {
            let end = area.last();
            *own == note && end.col == cell.col && end.row.index() + 1 == cell.row.index()
        });
        let first = above.map_or(cell, |(area, _)| area.first());
        if above.is_some() {
            self.0.pop();
        }
        self.0.push((Area::new(first, cell), note));
    }
}

/// `None` for a cell that already is what it says.
fn unread_text<'c>(cell: &'c CellInput<'_>, is_kept: bool) -> Option<&'c str> {
    let CellInput::Text(text) = cell else {
        return None;
    };
    (!is_kept).then_some(text)
}

/// The header of a table column keeps what the person wrote, also when it is a number.
fn read_header(text: &str, read: TypedInput) -> TypedInput {
    let input = if matches!(read.input, CellInput::Number(_)) {
        CellInput::Text(Cow::Owned(text.trim().to_owned()))
    } else {
        read.input
    };
    TypedInput {
        input,
        entry_code: Cow::Borrowed(""),
        note: None,
    }
}

/// Gives the reader of texts in a number locale.
pub(crate) type ReadTyping<'r> = dyn Fn(&str) -> Box<ReadText<'r>> + 'r;

impl CellStore {
    pub(super) fn typed_cells(
        &mut self,
        cells: &SheetArea,
        text: &str,
        read_typing: &ReadTyping<'_>,
    ) -> Result<Vec<TypedCells>, NoTyping> {
        let mut typed = Vec::new();
        for column in columns_of(cells.area) {
            let locale = self.number_locale(cells, column);
            let reader = read_typing(&locale);
            let mut known: FxHashMap<_, Option<TypedCells>> = FxHashMap::default();

            for alike in self.looks(cells, column) {
                let first = known
                    .entry((alike.look.shown, alike.look.is_header))
                    .or_insert_with(|| self.typed_into(&cells.sheet_id, &alike, text, &*reader))
                    .as_ref()
                    .ok_or_else(|| NoTyping::UnknownLocale(locale.clone()))?;
                typed.push(TypedCells {
                    area: alike.area,
                    ..first.clone()
                });
            }
        }

        Ok(typed)
    }

    /// A text that the number reader left as one can be a formula behind its sign, but not in the
    /// header of a table. The sign is asked for first, because nearly every text has none.
    fn take_sign(
        &self,
        read: &mut TypedInput,
        text: &str,
        cell: &PastedInto<'_>,
        runs_words: bool,
    ) {
        if !matches!(read.input, CellInput::Text(_)) {
            return;
        }
        let Some(formula) = self.signed_input(text, cell.sheet_id, cell.at, runs_words) else {
            return;
        };
        if self.format_code(cell.brought.unwrap_or(cell.shown)) != Some("@") {
            *read = formula;
        }
    }

    fn typed_into(
        &mut self,
        sheet_id: &SheetId,
        cells: &AlikeCells,
        text: &str,
        reader: &ReadText<'_>,
    ) -> Option<TypedCells> {
        let shown = cells.look.shown;
        let mut read = reader(text, self.format_code(shown), TextSource::Typed)?;
        if cells.look.is_header {
            read = read_header(text, read);
        } else {
            let cell = PastedInto {
                sheet_id,
                at: cells.area.first(),
                shown,
                is_header: false,
                brought: None,
                is_written: false,
            };
            self.take_sign(&mut read, text, &cell, true);
        }
        let TypedInput {
            input,
            entry_code,
            note,
        } = read;
        Some(TypedCells {
            area: cells.area,
            input,
            style: self.with_entry_format(shown, &entry_code),
            note,
        })
    }

    /// `None` for General.
    fn format_code(&self, style: StyleId) -> Option<&str> {
        let found = self.styles.get(style);
        let format = found.unwrap_or_else(|| self.styles.plain());
        format.number_format.as_ref()?.shown_code()
    }

    /// `None` when the style keeps its number format, or the entry needs none.
    fn with_entry_format(&mut self, style: StyleId, entry_code: &str) -> Option<u32> {
        let code = FormatCode::new(entry_code)
            .filter(|_| takes_entry_format(self.format_code(style), entry_code))?;
        let change = Style {
            number_format: Some(NumberFormat::Code(code)),
            ..Style::default()
        };
        Some(self.styles.changed(style, &change).number())
    }

    fn read_pasted(
        &mut self,
        text: &str,
        cell: &PastedInto<'_>,
        runs_formulas: bool,
        reader: &ReadText<'_>,
    ) -> Option<ReadCell<'static>> {
        let code = self.format_code(cell.brought.unwrap_or(cell.shown));
        // Other programs send General with every ordinary cell, which says nothing about a text.
        let brings_format = cell.brought.is_some() && code.is_some();
        let source = TextSource::Pasted {
            brings_format,
            runs_formulas,
        };
        let mut read = reader(text, code, source)?;
        if cell.is_header {
            read = read_header(text, read);
        } else {
            self.take_sign(&mut read, text, cell, runs_formulas);
        }

        // A format that came along shows the text as it was written.
        let style = if brings_format {
            None
        } else {
            let laid_on = cell.brought.filter(|_| cell.is_written);
            self.with_entry_format(laid_on.unwrap_or(cell.shown), &read.entry_code)
        };
        Some(ReadCell {
            input: read.input,
            style,
            note: read.note,
        })
    }

    /// Each text for the cell where it lands, by the format that comes along with it. Where
    /// none does, the cell's own only says whether it is a text cell.
    pub(super) fn read_texts(
        &mut self,
        cells: &SheetArea,
        texts: &UnreadTexts,
        brought: Option<BroughtStyles<'_>>,
        read_typing: &ReadTyping<'_>,
    ) -> Result<ReadTexts, NoTyping> {
        let refused = |reason: BlockError| NoTyping::Refused(reason.into());
        let fault = || NoTyping::Refused(ChangeRefusal::Fault("texts to read"));
        let given = texts.block.content().ok_or_else(fault)?;
        let kept: FxHashSet<_> = texts.kept.iter().map(|at| (at.row, at.column)).collect();
        let is_written = brought.is_some_and(|own| own.is_written);
        let mut brought_styles = brought.map(|own| own.styles.styles());

        let size = texts.block.size();
        let mut block = CellBlockBuilder::new(size, BlockParts::Content).map_err(refused)?;
        let mut styles = Vec::new();
        let mut noted = NotedCells::default();
        for (column, own_column) in (0..).zip(columns_of(cells.area)) {
            let locale = self.number_locale(cells, own_column);
            let reader = read_typing(&locale);
            let looks = self.looks(cells, own_column).into_iter();
            let look_of_each = looks.flat_map(|alike| {
                let look = (alike.look.shown, alike.look.is_header);
                (0..alike.cell_count()).map(move |_| look)
            });

            for ((row, own_row), look) in (0..).zip(cells.area.rows()).zip(look_of_each) {
                let (shown, is_header) = look;
                let along = brought_styles.as_mut().and_then(Iterator::next).flatten();
                let own_cell = CellPos {
                    row: own_row,
                    col: own_column,
                };
                let target = PastedInto {
                    sheet_id: &cells.sheet_id,
                    at: own_cell,
                    shown,
                    is_header,
                    brought: along.map(StyleId::from_number),
                    is_written,
                };
                let at = CellOffset { row, column };
                let found = given.cell(at).and_then(CellInput::from_block);
                let cell = found.ok_or_else(fault)?;

                let unread = unread_text(&cell, kept.contains(&(row, column)));
                let read = match unread {
                    Some(text) => self
                        .read_pasted(text, &target, texts.runs_formulas, &*reader)
                        .ok_or_else(|| NoTyping::UnknownLocale(locale.clone()))?,
                    None => ReadCell {
                        input: cell,
                        style: None,
                        note: None,
                    },
                };
                noted.add(own_cell, read.note);
                let content = read.input.source(&mut block).map_err(refused)?;
                block.set_content(at, content).map_err(refused)?;
                styles.push(read.style);
            }
        }

        let brings_styles = styles.iter().any(Option::is_some);
        Ok(ReadTexts {
            block: block.finish(),
            styles: brings_styles
                .then(|| StyleRuns::new(cells.area, styles).ok_or_else(fault))
                .transpose()?,
            noted: noted.0,
        })
    }

    pub(super) fn styles_after(
        &mut self,
        cells: &SheetArea,
        change: Option<&Style>,
    ) -> Result<StyleRuns, ChangeRefusal> {
        let mut known: FxHashMap<StyleId, StyleId> = FxHashMap::default();
        let mut after = Vec::new();
        for column in columns_of(cells.area) {
            for alike in self.looks(cells, column) {
                let look = alike.look;
                let entry = known.entry(look.shown);
                let style = *entry.or_insert_with(|| match change {
                    Some(laid_over) => self.styles.changed(look.shown, laid_over),
                    None => StyleId::NOT_LISTED,
                });
                let changed = (style != look.own).then_some(style.number());
                after.push((alike.cell_count(), changed));
            }
        }

        StyleRuns::from_counts(cells.area, after)
            .ok_or(ChangeRefusal::Fault("the styles after a change of them"))
    }

    fn number_locale(&self, cells: &SheetArea, column: Col) -> String {
        let settings = self.objects.document().settings(&cells.sheet_id);
        settings
            .and_then(|own| own.columns.get(column.index()))
            .and_then(|own| own.number_locale.clone())
            .unwrap_or_default()
    }
}

pub(super) fn columns_of(area: Area) -> impl Iterator<Item = Col> {
    (area.first().col.index()..=area.last().col.index()).filter_map(Col::new)
}
