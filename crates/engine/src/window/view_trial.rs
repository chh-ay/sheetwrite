//! TRIAL for move 10, never merged: `view` as `workbook-questions.md` has it. Several parts, typed
//! cells, each answer with its own texts, and shown numbers kept by the reader.

use rustc_hash::FxHashMap;

use super::{cell_text, CellStore, CondWindow, RangeValues, SheetHandle, WindowCells};
use crate::eval::number_format::{format_text, section_color};
use crate::eval::number_locale::{NumberLocale, NumberLocales};
use crate::types::{KIND_BOOL, KIND_EMPTY, KIND_ERROR, KIND_NUMBER, KIND_STRING};

const KEPT_LIMIT: usize = 16_384;
const ERROR_COLOR: u8 = u8::MAX;
/// Beside Excel's colors, 1 to 56: the number shows as General.
const GENERAL: u8 = 0x80;
const HEADER_WORDS: usize = 8;

#[derive(Debug, Default)]
struct ViewFormats {
    codes: Vec<String>,
    locales: Vec<NumberLocale>,
    style_codes: Vec<u32>,
    column_codes: Vec<u32>,
    column_tags: Vec<u32>,
    /// By code: whether it shows a text as something else, such as `@" kg"`.
    changes_text: Vec<bool>,
}

impl ViewFormats {
    /// Style 0 is a cell without one of its own, which shows its column's format.
    fn code_of(&self, style: u32, column: u32) -> u32 {
        let (codes, index) = match style {
            0 => (&self.column_codes, column),
            _ => (&self.style_codes, style),
        };
        codes.get(index as usize).copied().unwrap_or(0)
    }
}

/// Where a shown number stands in the memory's texts.
#[derive(Clone, Copy, Debug)]
struct KeptNumber {
    start: u32,
    end: u32,
    units: u32,
    color: u8,
}

/// What a reader keeps between two answers.
#[derive(Debug, Default)]
pub struct ViewMemory {
    formats: ViewFormats,
    /// By number, and code and locale as one number.
    shown: FxHashMap<(u64, u32), KeptNumber>,
    texts: String,
    ranges: RangeValues,
}

impl ViewMemory {
    pub fn set_formats(
        &mut self,
        locales: &[String],
        tags: &[String],
        codes: Vec<String>,
        [style_codes, column_codes, column_tags]: [Vec<u32>; 3],
    ) -> bool {
        let Some(known) = NumberLocales::new(locales) else {
            return false;
        };
        let tagged = tags.iter().map(|tag| known.get(tag).cloned());
        let Some(found) = tagged.collect::<Option<Vec<_>>>() else {
            return false;
        };
        self.clear();
        let changes =
            |code: &String| code != "@" && (code.contains('@') || code.split(';').count() > 3);
        self.formats = ViewFormats {
            changes_text: std::iter::once(false)
                .chain(codes.iter().map(changes))
                .collect(),
            codes,
            locales: found,
            style_codes,
            column_codes,
            column_tags,
        };
        true
    }

    fn number(&mut self, number: f64, style: u32, column: u32) -> KeptNumber {
        let formats = &self.formats;
        let texts = &mut self.texts;
        let code = formats.code_of(style, column);
        let tag = formats
            .column_tags
            .get(column as usize)
            .copied()
            .unwrap_or(0);
        let format = code * (formats.locales.len() as u32 + 1) + tag;
        *self
            .shown
            .entry((number.to_bits(), format))
            .or_insert_with(|| {
                let written = match code {
                    0 => "",
                    _ => formats.codes[code as usize - 1].as_str(),
                };
                let locale = match tag {
                    0 => NumberLocale::us(),
                    _ => &formats.locales[tag as usize - 1],
                };
                let text = locale.cell_text(number, written);
                let start = texts.len() as u32;
                texts.push_str(&text);
                KeptNumber {
                    start,
                    end: texts.len() as u32,
                    units: units_of(&text),
                    color: match code {
                        0 => GENERAL,
                        _ => section_color(number, written),
                    },
                }
            })
    }

    fn clear(&mut self) {
        self.shown.clear();
        self.texts.clear();
    }
}

fn units_of(text: &str) -> u32 {
    if text.is_ascii() {
        text.len() as u32
    } else {
        text.encode_utf16().count() as u32
    }
}

#[expect(
    variant_size_differences,
    reason = "a number is eight bytes, and most shown cells hold one"
)]
#[derive(Clone, Copy, Debug)]
enum SeenValue {
    Blank,
    Number(f64),
    Logical(bool),
    Text,
    Error(u8),
}

#[derive(Clone, Copy, Debug)]
struct SeenCell {
    value: SeenValue,
    /// Its place in the view's styles.
    style: u32,
    /// Where its text ends in the view's texts, in UTF-16 units.
    text_end: u32,
    color: u8,
}

struct View {
    rows: usize,
    columns: usize,
    cells: Vec<SeenCell>,
    texts: String,
    styles: Vec<u32>,
    rules: CondWindow,
}

fn seen(
    store: &CellStore,
    columns: &[u32],
    (window, rules): (WindowCells, CondWindow),
    memory: &mut ViewMemory,
) -> View {
    let mut cells = Vec::with_capacity(window.cell_count);
    let mut texts = String::with_capacity(window.cell_count * 8);
    let mut end = 0;
    for (slot, &column) in (0..window.cell_count).zip(columns.iter().cycle()) {
        let kind = window.kind(slot);
        let style = window
            .read(window.style_index_start, slot)
            .map_or(0, u32::from_le_bytes);
        let mut color = 0;
        let value = match kind {
            KIND_NUMBER => {
                let number = window.number(slot);
                if number.is_finite() {
                    let style_id = window.style_dict[style as usize];
                    let shown = memory.number(number, style_id, column);
                    texts.push_str(&memory.texts[shown.start as usize..shown.end as usize]);
                    end += shown.units;
                    color = shown.color;
                }
                SeenValue::Number(number)
            }
            KIND_BOOL => SeenValue::Logical(window.number(slot) != 0.0),
            KIND_STRING | KIND_ERROR => {
                let local = window.local_string_id(slot);
                let pool = window.pool_string_id(slot);
                let text = cell_text(pool, local, &store.strings, &window.strings).unwrap_or("");
                let formats = &memory.formats;
                let code = formats.code_of(window.style_dict[style as usize], column) as usize;
                if local < 0 && formats.changes_text.get(code) == Some(&true) {
                    let shown = format_text(text, &formats.codes[code - 1]);
                    texts.push_str(&shown);
                    end += units_of(&shown);
                } else {
                    texts.push_str(text);
                    end += units_of(text);
                }
                if local >= 0 {
                    SeenValue::Error(kind)
                } else {
                    SeenValue::Text
                }
            }
            _ => SeenValue::Blank,
        };
        cells.push(SeenCell {
            value,
            style,
            text_end: end,
            color,
        });
    }

    View {
        rows: window.n_rows,
        columns: window.n_cols,
        cells,
        texts,
        styles: window.style_dict,
        rules,
    }
}

/// This part would stand in `crates/wasm`.
fn pack(view: &View, packed: &mut Vec<u8>) {
    let start = packed.len();
    let count = view.cells.len();
    let numbers_start = (HEADER_WORDS * 4 + 2 * count).next_multiple_of(8);
    let values_start = numbers_start + 8 * count;
    let ends_start = values_start + 8 * view.rules.values.len();
    let styles_start = ends_start + 4 * count;
    let words_start = styles_start + 4 * count;
    let section = view.rules.section_len();
    let texts_start = words_start + 4 * (view.styles.len() + section);
    let total = (texts_start + view.texts.len()).next_multiple_of(8);
    packed.resize(start + words_start, 0);

    let part = &mut packed[start..];
    let mut errors = 0;
    let (head, rest) = part.split_at_mut(numbers_start);
    let (kinds, colors) = head[HEADER_WORDS * 4..].split_at_mut(count);
    let (numbers, after_numbers) = rest.split_at_mut(8 * count);
    let (values, after_values) = after_numbers.split_at_mut(8 * view.rules.values.len());
    let (ends, styles) = after_values.split_at_mut(4 * count);
    let slots = kinds
        .iter_mut()
        .zip(&mut colors[..count])
        .zip(numbers.as_chunks_mut::<8>().0)
        .zip(ends.as_chunks_mut::<4>().0)
        .zip(styles.as_chunks_mut::<4>().0);
    for (((((kind, color), number), end), style), cell) in slots.zip(&view.cells) {
        *color = cell.color;
        *end = cell.text_end.to_le_bytes();
        *style = cell.style.to_le_bytes();
        *kind = match cell.value {
            SeenValue::Blank => KIND_EMPTY,
            SeenValue::Number(shown) => {
                *number = shown.to_le_bytes();
                KIND_NUMBER
            }
            SeenValue::Logical(shown) => {
                *number = f64::from(shown).to_le_bytes();
                KIND_BOOL
            }
            SeenValue::Text => KIND_STRING,
            SeenValue::Error(stored) => {
                *color = ERROR_COLOR;
                errors += 1;
                stored
            }
        };
    }
    for (slot, value) in values
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(&view.rules.values)
    {
        *slot = value.to_le_bytes();
    }

    let header = [
        view.rows,
        view.columns,
        view.styles.len(),
        section,
        view.texts.len(),
        view.rules.values.len(),
        total,
        errors,
    ];
    for (slot, word) in part.as_chunks_mut::<4>().0.iter_mut().zip(header) {
        *slot = (word as u32).to_le_bytes();
    }

    let active = (section > 0).then_some(view.rules.active.len() as u32);
    let words = view
        .styles
        .iter()
        .copied()
        .chain(active)
        .chain(view.rules.active.iter().copied())
        .chain(view.rules.masks.iter().copied());
    packed.extend(words.flat_map(u32::to_le_bytes));
    packed.extend_from_slice(view.texts.as_bytes());
    packed.resize(start + total, 0);
}

impl CellStore {
    /// `parts` holds for each part its first row, the row after its last, the count of its
    /// columns, and the columns.
    #[must_use]
    pub fn view_trial(&self, sheet: u32, parts: &[u32], memory: &mut ViewMemory) -> Vec<u8> {
        if memory.shown.len() > KEPT_LIMIT {
            memory.clear();
        }

        let mut packed = Vec::new();
        let mut rest = parts;
        while let [first, end, count, after @ ..] = rest {
            let (columns, next) = after.split_at(*count as usize);
            rest = next;
            let handle = SheetHandle::from_raw(sheet);
            let rows = (*first as usize, *end as usize);
            if let Some(window) = self.read_window(handle, rows, columns, &mut memory.ranges) {
                pack(&seen(self, columns, window, memory), &mut packed);
            }
        }

        packed
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    #[ignore = "a timing"]
    fn steps_of_a_known_window() {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(15, 20_000);
        for row in 0..2_000_usize {
            for column in 0..15_usize {
                if column % 2 == 0 {
                    store.set_number(
                        sheet,
                        row,
                        column,
                        ((row * 7_919 + column * 7) % 100_000) as f64,
                        0,
                    );
                } else {
                    store.set_string(sheet, row, column, &format!("customer {row}-{column}"), 0);
                }
            }
        }
        let columns: Vec<u32> = (0..15).collect();
        let mut memory = ViewMemory::default();
        let codes = vec![
            "#,##0.00".to_owned(),
            "yyyy-mm-dd".to_owned(),
            "0.0%".to_owned(),
        ];
        let column_codes = (0..15)
            .map(|column| [0, 0, 1, 0, 2, 0, 3][column % 7])
            .collect();
        assert!(memory.set_formats(
            &[],
            &["en-US".to_owned()],
            codes,
            [vec![0, 0], column_codes, vec![1; 15]]
        ));
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        for frame in 0..4_000_usize {
            let first = 3 * (frame % 40);
            let started = Instant::now();
            let window = store
                .read_window(
                    SheetHandle::from_raw(sheet),
                    (first, first + 62),
                    &columns,
                    &mut memory.ranges,
                )
                .unwrap();
            times[0].push(started.elapsed().as_nanos());
            let started = Instant::now();
            let view = seen(&store, &columns, window, &mut memory);
            times[1].push(started.elapsed().as_nanos());
            let started = Instant::now();
            let mut packed = Vec::new();
            pack(&view, &mut packed);
            times[2].push(started.elapsed().as_nanos());
            assert!(!packed.is_empty());
        }
        for (name, times) in ["read_window", "seen", "pack"].iter().zip(&mut times) {
            times.sort_unstable();
            println!("{name}: {} ns", times[times.len() / 2]);
        }
    }

    /// The first window after an edit reads a color scale's whole range again, wherever the
    /// values are kept; scrolling reads it once.
    #[test]
    #[ignore = "a timing"]
    fn a_color_scale_over_a_large_range() {
        const ROWS: usize = 100_000;
        let mut store = CellStore::new();
        let sheet = store.add_sheet(15, ROWS);
        for row in 0..ROWS {
            for column in 0..15_usize {
                let number = ((row * 7_919 + column * 7) % 100_000) as f64;
                store.set_number(sheet, row, column, number, 0);
            }
        }
        store.set_conditional_rules(
            sheet,
            &[10],
            &[0, 0, ROWS as u32 - 1, 0],
            &[0.0],
            vec![String::new()],
            &[0],
            &[2.0, 0.0, 0.0, 1.0, 0.0],
            vec![String::new(); 2],
            &[],
        );
        let columns: Vec<u32> = (0..15).collect();
        let part: Vec<u32> = [100, 162, 15].into_iter().chain(0..15).collect();
        let mut memory = ViewMemory::default();
        assert!(memory.set_formats(
            &[],
            &["en-US".to_owned()],
            Vec::new(),
            [vec![0, 0], vec![0; 15], vec![1; 15]]
        ));

        let mut times = [const { Vec::new() }; 4];
        for frame in 0..600_usize {
            // The edited cell is outside the window; in every other frame nothing changes.
            let edited = frame % 2 == 0;
            if edited {
                store.set_number(sheet, 5_000 + frame % 7, 0, 200_000.0 + frame as f64, 0);
            }
            for way in [frame / 2 % 2, 1 - frame / 2 % 2] {
                let started = Instant::now();
                if way == 0 {
                    let mut window = store.get_window(sheet, 100, 162, &columns);
                    assert_eq!(window.take_conditional_values().len(), 2);
                } else {
                    assert!(!store.view_trial(sheet, &part, &mut memory).is_empty());
                }
                times[way + 2 * usize::from(!edited)].push(started.elapsed().as_nanos());
            }
            let kept = memory.ranges.by_rule.values().next().unwrap();
            let super::super::RangeStats::Thresholds(kept) = &**kept else {
                panic!("a scale has thresholds");
            };
            assert_eq!(kept[1], 200_000.0 + (frame - frame % 2) as f64);
        }
        for (name, times) in [
            "after an edit, today",
            "after an edit, view",
            "no edit, today",
            "no edit, view",
        ]
        .iter()
        .zip(&mut times)
        {
            times.sort_unstable();
            println!(
                "{name}: {} us, 95th {} us",
                times[times.len() / 2] / 1_000,
                times[times.len() * 95 / 100] / 1_000
            );
        }
    }
}
