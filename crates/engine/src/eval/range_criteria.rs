//! Criteria folds over shared range views, with typed literal-column scans.

use std::ops::Range;

use super::clipped_range::written_cells;
use super::criteria::{Criterion, IfExtreme, IfSum};
use super::equal_numbers::NumberBand;
use super::range_reader::RangeReader;
use super::range_view::{LiteralColumn, LiteralColumns};
use super::settled_columns::SettledRange;
use super::work_budget::{self, READ_VALUE};
use super::EvalPass;

use crate::calc::CmpOp;
use crate::cells::{payload_num, payload_str_id};
use crate::convert::f64_from_usize;
use crate::store::CellStore;
use crate::types::{
    string_from_pool_ref, CellRange, EvalResult, FormulaError, StringStorage, Value, KIND_BOOL,
    KIND_NUMBER, KIND_STRING,
};

#[cfg(test)]
thread_local! {
    /// Calls of the kernel, so tests can tell it ran.
    static KERNEL_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A criteria fold and its equally shaped ranges. Every cell is read even
/// when a prior criterion rejects its row, preserving loading and error order.
pub(super) struct CriteriaRead<'a, 'c, 'r> {
    pub(super) fold: CriteriaFold,
    pub(super) values: Option<&'r mut RangeReader<'a>>,
    pub(super) criteria: &'r mut [(RangeReader<'a>, &'c Criterion)],
    /// IFS reads its value range first; IF reads its criterion range first.
    pub(super) value_first: bool,
}

impl<'a, 'c, 'r> CriteriaRead<'a, 'c, 'r> {
    /// The result from whole columns, when every range of this single-column
    /// read holds literals or settled results and the literal kernel takes it.
    fn whole_columns_result(
        &self,
        store: &CellStore,
        rows: usize,
        pass: &mut EvalPass<'_>,
    ) -> Option<EvalResult> {
        let sources: Vec<_> = self
            .criteria
            .iter()
            .map(|(range, _)| ColumnSource::of(range, pass))
            .collect::<Option<_>>()?;
        let criteria: Vec<_> = sources
            .iter()
            .zip(self.criteria.iter())
            .map(|(source, (_, criterion))| Some((source.column(rows)?, *criterion)))
            .collect::<Option<_>>()?;

        let value_source = match &self.values {
            Some(range) => Some(ColumnSource::of(range, pass)?),
            None => None,
        };
        let values = match &value_source {
            Some(source) => Some(source.column(rows)?),
            None => None,
        };
        store.criteria_columns_family(self.fold, values, &criteria, rows)
    }

    fn readers<'s>(&'s self) -> impl Iterator<Item = &'s RangeReader<'a>> + use<'s, 'a, 'c, 'r> {
        let values = self.values.iter().map(|reader| &**reader);
        self.criteria.iter().map(|(reader, _)| reader).chain(values)
    }

    /// The rows from `start` on that the same ranges store, as wide as the
    /// widest of them.
    fn strip(&self, start: usize) -> Option<Strip> {
        let shapes = || {
            self.readers()
                .map(RangeReader::stored_shape)
                .filter(|&(rows, _)| rows > start)
        };
        let end = shapes().map(|(rows, _)| rows).min()?;
        let columns = shapes().map(|(_, columns)| columns).max()?;

        Some(Strip {
            rows: start..end,
            columns,
        })
    }

    /// Folds in row-major order. Single-column ranges of dense literals are
    /// matched as whole columns; any other shape reads through each view's
    /// page cursor.
    ///
    /// Ranges can reach past what their sheets store, each a different way. A
    /// long and a wide one have few cells between them, but span a huge
    /// rectangle, so the walk goes strip by strip over the cells that a range
    /// stores. Past those, every cell of every range is empty and only counted.
    pub(super) fn finish(self, store: &CellStore, pass: &mut EvalPass<'_>) -> EvalResult {
        let Some((first, _)) = self.criteria.first() else {
            return Value::Error(FormulaError::Value);
        };
        let written = first.written();

        let (mut rows, mut columns, mut read) = (0, 0, 0.0);
        while let Some(strip) = self.strip(rows) {
            columns = columns.max(strip.columns);
            read += f64_from_usize(strip.rows.len()) * f64_from_usize(strip.columns);
            rows = strip.rows.end;
        }

        let counts_empty = self
            .criteria
            .iter()
            .all(|(_, one)| one.matches(&Value::Blank));
        let unread = if counts_empty {
            written_cells(written) - read
        } else {
            0.0
        };

        if columns == 1 {
            let whole = self.whole_columns_result(store, rows, pass);
            match (self.fold, whole) {
                (CriteriaFold::Count, Some(Value::Number(count))) => {
                    return Value::number(count + unread)
                }
                (_, Some(result)) => return result,
                (_, None) => {}
            }
        }

        self.walk(unread, pass)
    }

    /// Folds the strips cell by cell. `unread` empty cells that match come on
    /// top of the count.
    fn walk(mut self, unread: f64, pass: &mut EvalPass<'_>) -> EvalResult {
        let mut folded = Folded {
            count: unread,
            sums: IfSum::new(),
            extremes: IfExtreme::new(matches!(self.fold, CriteriaFold::Extreme { maximum: true })),
        };

        let mut start = 0;
        while let Some(strip) = self.strip(start) {
            start = strip.rows.end;
            let values = self.values.iter_mut().map(|reader| &mut **reader);
            let criteria = self.criteria.iter_mut().map(|(reader, _)| reader);
            criteria
                .chain(values)
                .for_each(|reader| reader.cover(strip.rows.clone(), strip.columns));

            if let Err(error) = self.fold_strip(strip, &mut folded, pass) {
                return Value::Error(error);
            }
        }

        match self.fold {
            CriteriaFold::Count => Value::number(folded.count),
            CriteriaFold::Sum { average } => folded.sums.finish(average),
            CriteriaFold::Extreme { .. } => folded.extremes.finish(),
        }
    }

    fn fold_strip(
        &mut self,
        strip: Strip,
        folded: &mut Folded,
        pass: &mut EvalPass<'_>,
    ) -> Result<(), FormulaError> {
        let ranges = self.readers().count();
        work_budget::charge(strip.rows.len() * strip.columns * ranges, READ_VALUE)?;

        for _ in strip.rows {
            for _ in 0..strip.columns {
                self.fold_next(folded, pass)?;
            }
        }

        Ok(())
    }

    /// Reads the next cell of every range and folds it when all criteria match.
    fn fold_next(
        &mut self,
        folded: &mut Folded,
        pass: &mut EvalPass<'_>,
    ) -> Result<(), FormulaError> {
        let mut value = if self.value_first {
            self.read_value(pass)?
        } else {
            None
        };

        let mut matched = true;
        for (reader, criterion) in self.criteria.iter_mut() {
            let candidate = reader.next_allow_errors(pass)?.ok_or(FormulaError::Value)?;
            matched &= criterion.matches(&candidate);
        }

        if !self.value_first {
            value = self.read_value(pass)?;
        }

        if !matched {
            return Ok(());
        }

        match (self.fold, value) {
            (CriteriaFold::Count, _) => {
                folded.count += 1.0;
                Ok(())
            }
            (CriteriaFold::Sum { .. }, Some(cell)) => folded.sums.add(&cell),
            (CriteriaFold::Extreme { .. }, Some(cell)) => folded.extremes.add(&cell),
            (_, None) => Err(FormulaError::Value),
        }
    }

    fn read_value(&mut self, pass: &mut EvalPass<'_>) -> Result<Option<Value>, FormulaError> {
        self.values.as_mut().map_or(Ok(None), |range| {
            range
                .next_allow_errors(pass)?
                .map(Some)
                .ok_or(FormulaError::Value)
        })
    }
}

/// Rows of the ranges, counted from their start, and the columns to read there.
struct Strip {
    rows: Range<usize>,
    columns: usize,
}

struct Folded {
    count: f64,
    sums: IfSum,
    extremes: IfExtreme,
}

/// Whether two ranges are written with the same rows and columns.
pub(super) const fn same_written_shape(left: CellRange, right: CellRange) -> bool {
    left.row_end - left.row_start == right.row_end - right.row_start
        && left.col_end - left.col_start == right.col_end - right.col_start
}

/// Where the column of a criteria range stands: in the sheet, or in the results
/// a pass keeps.
enum ColumnSource<'a> {
    Stored(LiteralColumns<'a>),
    Settled(SettledRange),
}

impl<'a> ColumnSource<'a> {
    fn of(range: &RangeReader<'a>, pass: &mut EvalPass<'_>) -> Option<Self> {
        range
            .literal_columns()
            .map(Self::Stored)
            .or_else(|| range.settled_range(pass).map(Self::Settled))
    }

    /// The only column, cut to its first `rows` rows.
    fn column(&self, rows: usize) -> Option<LiteralColumn<'_>> {
        match self {
            Self::Stored(columns) => column_rows(columns, rows),
            Self::Settled(range) => range.only_column()?.first_rows(rows),
        }
    }
}

/// What a criteria call computes from the cells whose criteria all match.
#[derive(Clone, Copy)]
pub(super) enum CriteriaFold {
    /// `COUNTIF` and `COUNTIFS`.
    Count,
    /// `SUMIF(S)`, or `AVERAGEIF(S)` when `average` is set.
    Sum { average: bool },
    /// `MAXIFS`, or `MINIFS` when `maximum` is unset.
    Extreme { maximum: bool },
}

/// How a criterion answers a finite number cell: one comparison, or the same
/// answer for every number (text, boolean and pattern criteria).
#[expect(
    variant_size_differences,
    reason = "a 24-byte `Copy` test built once per criterion; boxing the comparison would add a pointer chase per cell"
)]
#[derive(Clone, Copy)]
enum NumberTest {
    Compare(CmpOp, NumberBand),
    Always(bool),
}

/// A criterion with its answers, decided once per call, for the cells that
/// need no text comparison: numbers, blanks, booleans, non-finite numbers
/// (which read as `#NUM!`) and text missing from the pool (`#REF!`).
struct CellTest<'c> {
    criterion: &'c Criterion,
    number: NumberTest,
    blank: bool,
    when_true: bool,
    when_false: bool,
    non_finite: bool,
    missing_text: bool,
}

impl<'c> CellTest<'c> {
    /// The test of `criterion` for the cells of one column.
    fn new(criterion: &'c Criterion, LiteralColumn { payloads, .. }: LiteralColumn<'_>) -> Self {
        // Any finite number answers like `matches_number` when there is no
        // comparison; zero is one.
        let number = criterion.number_comparison(payloads).map_or_else(
            || NumberTest::Always(criterion.matches_number(0.0)),
            |(op, band)| NumberTest::Compare(op, band),
        );

        Self {
            criterion,
            number,
            blank: criterion.matches(&Value::Blank),
            when_true: criterion.matches(&Value::Bool(true)),
            when_false: criterion.matches(&Value::Bool(false)),
            non_finite: criterion.matches(&Value::Error(FormulaError::Num)),
            missing_text: criterion.matches(&Value::Error(FormulaError::Ref)),
        }
    }

    /// Whether the literal cell `(kind, payload)` matches, as
    /// `Criterion::matches` would on the cell's value. The float operators
    /// answer as the `partial_cmp` ordering `Criterion::matches` uses.
    #[inline]
    fn matches(&self, strings: &StringStorage, kind: u8, payload: u64) -> bool {
        match kind {
            KIND_NUMBER => {
                let number = payload_num(payload);
                if !number.is_finite() {
                    return self.non_finite;
                }
                self.criterion.matches_number(number)
            }
            KIND_STRING => string_from_pool_ref(strings, payload_str_id(payload))
                .map_or(self.missing_text, |text| self.criterion.matches_text(text)),
            KIND_BOOL if payload_num(payload) != 0.0 => self.when_true,
            KIND_BOOL => self.when_false,
            _ => self.blank,
        }
    }

    /// The answers for a finite number below, equal to and above the
    /// criterion's number; with no comparison all three are the same answer
    /// and the band is unused.
    const fn number_answers(&self) -> (NumberBand, [bool; 3]) {
        match self.number {
            NumberTest::Compare(op, band) => {
                let answers = match op {
                    CmpOp::Eq => [false, true, false],
                    CmpOp::Ne => [true, false, true],
                    CmpOp::Lt => [true, false, false],
                    CmpOp::Le => [true, true, false],
                    CmpOp::Gt => [false, false, true],
                    CmpOp::Ge => [false, true, true],
                };
                (band, answers)
            }
            NumberTest::Always(answer) => (
                NumberBand {
                    low: 0.0,
                    high: 0.0,
                },
                [answer; 3],
            ),
        }
    }

    /// Matches one column into `mask`, one bit per row. The first criterion
    /// writes every word; later ones clear the bits of rows they reject and
    /// skip words with no row left. A finite number against a finite operand
    /// is below, equal to or above it, so its answer is one select of three,
    /// without a branch per comparison operator. A text cell's answer depends
    /// only on its pool id, and a column usually repeats a few values, so the
    /// answers for the last two ids seen are reused for this column only.
    fn mask_column(
        &self,
        strings: &StringStorage,
        LiteralColumn { kinds, payloads }: LiteralColumn<'_>,
        mask: &mut [u64],
        first: bool,
    ) {
        let answers = self.number_answers();
        let mut texts = TextAnswers::default();
        let chunks = kinds.chunks(MASK_ROWS).zip(payloads.chunks(MASK_ROWS));
        for (word, (kinds, payloads)) in mask.iter_mut().zip(chunks) {
            if !first && *word == 0 {
                continue;
            }
            let cells = LiteralColumn { kinds, payloads };
            let bits = self.mask_word(strings, cells, answers, &mut texts);
            *word = if first { bits } else { *word & bits };
        }
    }

    /// The match bits of up to [`MASK_ROWS`] cells, for [`Self::mask_column`].
    #[inline]
    fn mask_word(
        &self,
        strings: &StringStorage,
        LiteralColumn { kinds, payloads }: LiteralColumn<'_>,
        (NumberBand { low, high }, [below, equal, above]): (NumberBand, [bool; 3]),
        texts: &mut TextAnswers,
    ) -> u64 {
        let mut bits = 0;
        for (bit, (&kind, &payload)) in kinds.iter().zip(payloads).enumerate() {
            let number = payload_num(payload);
            let matched = if kind == KIND_NUMBER && number.is_finite() {
                (number < low && below)
                    || (number >= low && number <= high && equal)
                    || (number > high && above)
            } else if kind == KIND_STRING {
                let id = payload_str_id(payload);
                texts.answer(id, || self.matches(strings, kind, payload))
            } else {
                self.matches(strings, kind, payload)
            };
            bits |= u64::from(matched) << bit;
        }
        bits
    }
}

/// Rows per word of a match mask.
const MASK_ROWS: usize = u64::BITS as usize;

/// A text cell's answer to a criterion, kept by its string pool id.
#[derive(Clone, Copy)]
struct TextAnswer {
    id: u32,
    matched: bool,
}

/// The answers for the last two text ids a column scan met.
#[derive(Default)]
struct TextAnswers {
    known: [Option<TextAnswer>; 2],
    next: usize,
}

impl TextAnswers {
    /// The kept answer for `id`, or `compute`'s, which replaces the older
    /// of the two kept.
    #[inline]
    fn answer(&mut self, id: u32, compute: impl FnOnce() -> bool) -> bool {
        let known = self.known.iter().flatten().find(|known| known.id == id);
        if let Some(&TextAnswer { matched, .. }) = known {
            return matched;
        }
        let matched = compute();
        self.known[self.next] = Some(TextAnswer { id, matched });
        self.next ^= 1;
        matched
    }
}

/// The value the sum and extreme folds see for a literal cell. They skip
/// text, so a text cell reads as blank instead of copying its string.
#[inline]
fn folded_value(strings: &StringStorage, kind: u8, payload: u64) -> Value {
    match kind {
        KIND_NUMBER => Value::number(payload_num(payload)),
        KIND_STRING => match string_from_pool_ref(strings, payload_str_id(payload)) {
            Some(_) => Value::Blank,
            None => Value::Error(FormulaError::Ref),
        },
        KIND_BOOL => Value::Bool(payload_num(payload) != 0.0),
        _ => Value::Blank,
    }
}

impl CellStore {
    /// Folds single-column literal ranges: each criterion masks its whole
    /// column, and the fold reads only the matched rows, lowest first, so sums
    /// add in row order. `None` when a column is shorter than the first range.
    ///
    /// Out of line, and named `*_family`, so its loops stay out of `eval_ast`.
    #[inline(never)]
    pub(super) fn criteria_columns_family(
        &self,
        fold: CriteriaFold,
        values: Option<LiteralColumn<'_>>,
        criteria: &[(LiteralColumn<'_>, &Criterion)],
        rows: usize,
    ) -> Option<EvalResult> {
        let mut columns = Vec::new();
        columns.try_reserve_exact(criteria.len()).ok()?;
        columns.extend(
            criteria
                .iter()
                .map(|&(column, criterion)| (column, CellTest::new(criterion, column))),
        );

        #[cfg(test)]
        KERNEL_CALLS.with(|calls| calls.set(calls.get() + 1));

        Some(self.fold_matched_rows(fold, values, &columns, rows))
    }

    /// [`Self::criteria_columns_family`]'s mask and fold over matched rows.
    /// Always inlined: as a separate wasm function, JavaScriptCore's
    /// optimizing tier ran `criteria-multi-range-edit` about 15% slower.
    #[inline(always)]
    fn fold_matched_rows(
        &self,
        fold: CriteriaFold,
        values: Option<LiteralColumn<'_>>,
        criteria: &[(LiteralColumn<'_>, CellTest<'_>)],
        rows: usize,
    ) -> EvalResult {
        let strings = &self.strings;
        let words = rows.div_ceil(MASK_ROWS);
        let mut mask = Vec::new();
        if mask.try_reserve_exact(words).is_err() {
            return Value::Error(FormulaError::Num);
        }
        mask.resize(words, 0);

        for (index, (column, test)) in criteria.iter().enumerate() {
            test.mask_column(strings, *column, &mut mask, index == 0);
        }

        if matches!(fold, CriteriaFold::Count) {
            let count: u64 = mask.iter().map(|word| u64::from(word.count_ones())).sum();
            return Value::number(count as f64);
        }

        fold_masked_values(fold, strings, &mask, values).unwrap_or_else(Value::Error)
    }
}

/// `fold` over the cells of `values` in the rows `mask` keeps. `#VALUE!`
/// when a row is kept but there are no values.
fn fold_masked_values(
    fold: CriteriaFold,
    strings: &StringStorage,
    mask: &[u64],
    values: Option<LiteralColumn<'_>>,
) -> Result<EvalResult, FormulaError> {
    let mut sums = IfSum::new();
    let mut extremes = IfExtreme::new(matches!(fold, CriteriaFold::Extreme { maximum: true }));
    for (word, &word_bits) in mask.iter().enumerate() {
        let mut bits = word_bits;
        while bits != 0 {
            let row = word * MASK_ROWS + bits.trailing_zeros() as usize;
            bits &= bits - 1;

            let Some(LiteralColumn { kinds, payloads }) = values else {
                return Err(FormulaError::Value);
            };
            let (kind, payload) = (kinds[row], payloads[row]);
            let number = payload_num(payload);
            match fold {
                CriteriaFold::Sum { .. } if kind == KIND_NUMBER && number.is_finite() => {
                    sums.add_number(number);
                }
                CriteriaFold::Sum { .. } => sums.add(&folded_value(strings, kind, payload))?,
                CriteriaFold::Count | CriteriaFold::Extreme { .. } => {
                    extremes.add(&folded_value(strings, kind, payload))?;
                }
            }
        }
    }
    Ok(match fold {
        CriteriaFold::Sum { average } => sums.finish(average),
        CriteriaFold::Count | CriteriaFold::Extreme { .. } => extremes.finish(),
    })
}

/// The first column of `columns` cut to `rows` rows, when it has them.
fn column_rows<'a>(columns: &LiteralColumns<'a>, rows: usize) -> Option<LiteralColumn<'a>> {
    columns.columns.first()?.first_rows(rows)
}

#[cfg(test)]
mod tests {
    use super::KERNEL_CALLS;

    use crate::eval::range_reader::{CellResult, LITERAL_COLUMNS_OFF};
    use crate::store::CellStore;
    use crate::tests::support::shown;

    const ROWS: usize = 24;

    /// Criteria of every kind the parser produces: comparisons against
    /// numbers, text and booleans, blanks, wildcards and numeric text.
    const CRITERIA: &[&str] = &[
        "\">5\"",
        "\"<=0\"",
        "\"=\"",
        "\"<>\"",
        "\"\"",
        "\"abc\"",
        "\"ABC\"",
        "\"a*\"",
        "\"<>a*\"",
        "\"?b?\"",
        "\">b\"",
        "\"<B\"",
        "\"TRUE\"",
        "\"<>FALSE\"",
        "\"10\"",
        "\"=10\"",
        "\"<>10\"",
        "\">=2.5\"",
        "\"#REF!\"",
        "5",
        "TRUE",
        "FALSE",
        "Z1",
        "\"~*\"",
        "\" abc \"",
    ];

    /// A sheet whose columns A–E mix numbers, text, booleans, blanks and a
    /// non-finite number, which reads as `#NUM!`.
    fn mixed_store() -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(26, ROWS + 4);
        let texts = [
            "abc", "ABC", "a*", "Abd", "b", "", "10", "xbx", "#REF!", "*", "B",
        ];

        let cells = (0..ROWS).flat_map(|row| (0..5).map(move |column| (row, column)));
        for (row, column) in cells {
            let text = texts[(row + column) % texts.len()];
            match (row * 7 + column * 3) % 6 {
                0 => store.set_number(sheet, row, column, row as f64 - 4.5 + column as f64, 0),
                1 => store.set_string(sheet, row, column, text, 0),
                2 => store.set_bool(sheet, row, column, (row + column) % 2 == 0, 0),
                3 => store.set_number(sheet, row, column, ((row * 3 + column) % 12) as f64, 0),
                4 => {}
                _ => store.set_number(sheet, row, column, 10.0, 0),
            }
        }

        store.set_number(sheet, 3, 1, f64::INFINITY, 0);
        (store, sheet)
    }

    /// A range argument that is worked out twice doubles the time with every
    /// level, so this formula would keep the test busy for minutes.
    #[test]
    fn a_formula_nested_in_range_arguments_is_worked_out_once() {
        const LEVELS: usize = 20;
        let calls = [
            ("COUNTIF(IF(?>5,A1:A2,B1:B2),1)", "0"),
            ("SUMIFS(IF(?>5,A1:A2,B1:B2),B1:B2,1)", "0"),
            ("COUNTBLANK(IF(?>5,A1:A2,B1:B2))", "2"),
            ("XMATCH(1,IF(?>5,A1:A2,1))", "1"),
            ("EDATE(LAMBDA(x,x)(?),0)", "1"),
        ];
        let mut store = CellStore::new();
        let sheet = store.add_sheet(3, calls.len());

        for (row, (call, _)) in calls.iter().enumerate() {
            let formula = (0..LEVELS).fold("1".to_owned(), |inner, _| call.replace('?', &inner));
            store.set_formula(sheet, row, 2, &format!("={formula}"), 0);
        }
        store.recompute(sheet);

        for (row, (_, expected)) in calls.iter().enumerate() {
            assert_eq!(shown(&store, sheet, row, 2), *expected);
        }
    }

    fn formulas() -> Vec<String> {
        let last = ROWS;
        let mut sources = Vec::new();

        for criterion in CRITERIA {
            sources.push(format!("=COUNTIF(A1:A{last},{criterion})"));
            sources.push(format!("=SUMIF(A1:A{last},{criterion},C1:C{last})"));
            sources.push(format!("=AVERAGEIF(B1:B{last},{criterion},C1:C{last})"));
            sources.push(format!(
                "=COUNTIFS(A1:A{last},{criterion},D1:D{last},\"<>b\")"
            ));
            sources.push(format!(
                "=SUMIFS(C1:C{last},A1:A{last},{criterion},E1:E{last},\">0\")"
            ));
            sources.push(format!("=SUMIFS(B1:B{last},A1:A{last},{criterion})"));
            sources.push(format!("=MAXIFS(E1:E{last},D1:D{last},{criterion})"));
            sources.push(format!(
                "=MINIFS(B1:B{last},A1:A{last},{criterion},C1:C{last},\"<>\")"
            ));
        }

        sources
    }

    fn results(literal_columns: bool) -> Vec<CellResult> {
        LITERAL_COLUMNS_OFF.with(|off| off.set(!literal_columns));
        let (mut store, sheet) = mixed_store();
        let sources = formulas();

        for (index, source) in sources.iter().enumerate() {
            store.set_formula(sheet, index % ROWS, 6 + index.div_euclid(ROWS), source, 0);
        }
        store.recompute(sheet);
        LITERAL_COLUMNS_OFF.with(|off| off.set(false));

        (0..sources.len())
            .map(|index| {
                CellResult::from(store.get_cell(sheet, index % ROWS, 6 + index.div_euclid(ROWS)))
            })
            .collect()
    }

    #[test]
    fn literal_criteria_match_the_cell_by_cell_walk() {
        let walked = results(false);

        KERNEL_CALLS.with(|calls| calls.set(0));
        let scanned = results(true);
        let kernel_calls = KERNEL_CALLS.with(std::cell::Cell::get);

        assert_eq!(
            kernel_calls,
            scanned.len(),
            "every formula takes the literal kernel"
        );
        for ((source, walked), scanned) in formulas().iter().zip(&walked).zip(&scanned) {
            assert_eq!(walked, scanned, "{source}");
        }
    }

    /// A sheet of `rows` rows: row numbers in A, text, logical values,
    /// blanks and ones in B, and tenths with gaps in C.
    fn long_store(rows: usize) -> (CellStore, u32) {
        let mut store = CellStore::new();
        let sheet = store.add_sheet(4, rows);
        for row in 0..rows {
            store.set_number(sheet, row, 0, row as f64, 0);
            match row % 5 {
                0 => store.set_string(sheet, row, 1, "abc", 0),
                1 => store.set_string(sheet, row, 1, "b", 0),
                2 => store.set_bool(sheet, row, 1, row % 2 == 0, 0),
                3 => {}
                _ => store.set_number(sheet, row, 1, 1.0, 0),
            }
            if row % 7 != 0 {
                store.set_number(sheet, row, 2, (row % 13) as f64 * 0.1, 0);
            }
        }
        (store, sheet)
    }

    /// Columns longer than one mask word, where later criteria skip words
    /// the first one emptied, give the cell-by-cell walk's results.
    #[test]
    fn long_columns_match_the_cell_by_cell_walk() {
        const LONG: usize = 300;
        let sources = [
            format!("=COUNTIF(A1:A{LONG},\">=150\")"),
            format!("=COUNTIFS(A1:A{LONG},\"<64\",B1:B{LONG},\"<>b\")"),
            format!("=SUMIFS(C1:C{LONG},A1:A{LONG},\">200\",B1:B{LONG},\"a*\")"),
            format!("=SUMIF(A1:A{LONG},\"<>7\",C1:C{LONG})"),
            format!("=AVERAGEIFS(C1:C{LONG},A1:A{LONG},\">=0\",B1:B{LONG},TRUE)"),
            format!("=MAXIFS(C1:C{LONG},A1:A{LONG},\"<128\")"),
            format!("=MINIFS(C1:C{LONG},B1:B{LONG},\"\")"),
        ];
        let results = |literal_columns: bool| {
            LITERAL_COLUMNS_OFF.with(|off| off.set(!literal_columns));
            let (mut store, sheet) = long_store(LONG);
            for (index, source) in sources.iter().enumerate() {
                store.set_formula(sheet, index, 3, source, 0);
            }
            store.recompute(sheet);
            LITERAL_COLUMNS_OFF.with(|off| off.set(false));
            (0..sources.len())
                .map(|index| {
                    let cell = store.get_cell(sheet, index, 3);
                    (cell.kind(), cell.num().to_bits(), cell.string())
                })
                .collect::<Vec<_>>()
        };

        let walked = results(false);
        let scanned = results(true);
        for ((source, walked), scanned) in sources.iter().zip(&walked).zip(&scanned) {
            assert_eq!(walked, scanned, "{source}");
        }
    }

    /// A non-finite number reads as `#NUM!`: it meets an error or `<>`
    /// criterion and no numeric comparison, and fails a sum, average or
    /// extreme that includes it. Dense and paged storage give the same
    /// results. A1:A10 hold 1 to 10 with an infinity in A3 and a negative
    /// infinity in A7; B1:B10 hold 1 to 10.
    #[test]
    fn non_finite_numbers_read_as_errors_in_both_storage_modes() {
        const CASES: &[(&str, &str)] = &[
            ("=COUNTIF(A1:A10,\">0\")", "8"),
            ("=COUNTIF(A1:A10,\">=5\")", "5"),
            ("=COUNTIF(A1:A10,\"<0\")", "0"),
            ("=COUNTIF(A1:A10,\"<>3\")", "10"),
            ("=COUNTIF(A1:A10,\"#NUM!\")", "2"),
            ("=COUNTIFS(A1:A10,\">0\",B1:B10,\">0\")", "8"),
            ("=SUMIF(A1:A10,\">0\")", "45"),
            ("=SUMIF(B1:B10,\">0\",A1:A10)", "#NUM!"),
            ("=SUMIFS(B1:B10,A1:A10,\">0\")", "45"),
            ("=AVERAGEIF(A1:A10,\">0\")", "5.625"),
            ("=AVERAGEIFS(B1:B10,A1:A10,\"<0\")", "#DIV/0!"),
            ("=MAXIFS(A1:A10,B1:B10,\">7\")", "10"),
            ("=MINIFS(A1:A10,B1:B10,\">0\")", "#NUM!"),
        ];
        for paged in [false, true] {
            let mut store = CellStore::new();
            let sheet = if paged {
                let sheet = store.add_paged_sheet(4, 20, 20, 0, 0);
                store.begin_page_load();
                sheet
            } else {
                store.add_sheet(4, 20)
            };
            for row in 0..10 {
                store.set_number(sheet, row, 0, (row + 1) as f64, 0);
                store.set_number(sheet, row, 1, (row + 1) as f64, 0);
            }
            store.set_number(sheet, 2, 0, f64::INFINITY, 0);
            store.set_number(sheet, 6, 0, f64::NEG_INFINITY, 0);
            store.commit_sources();
            for (row, (formula, _)) in CASES.iter().enumerate() {
                store.set_formula(sheet, row, 3, formula, 0);
            }
            store.commit_sources();
            store.recompute(sheet);
            let failures: Vec<String> = CASES
                .iter()
                .enumerate()
                .filter_map(|(row, &(formula, expected))| {
                    let actual = shown(&store, sheet, row, 3);
                    (actual != expected)
                        .then(|| format!("{formula}: expected {expected}, got {actual}"))
                })
                .collect();
            assert!(
                failures.is_empty(),
                "paged={paged}\n{}",
                failures.join("\n")
            );
        }
    }
}
