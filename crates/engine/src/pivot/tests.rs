use std::cell::Cell;
use std::rc::Rc;

use super::cache::{PivotCache, MAX_PIVOT_GROUPS};
use super::exact_sum::ExactSum;
use super::filters::PivotFilter;
use super::layout::options::{Form, OutputOptions};
use super::layout::LayoutFor;
use super::plan::{Aggregation, PivotDefinition, PivotValue};
use super::source::PivotSource;
use super::update::SourceChange;
use crate::eval::analysis::grouping::{compare_group_values, key_part};
use crate::eval::fold_case_into;
use crate::types::{FormulaError, Value};

struct Source {
    rows: usize,
    reads: Cell<usize>,
    changed: bool,
}

impl PivotSource for Source {
    fn rows(&self) -> usize {
        self.rows
    }
    fn width(&self) -> usize {
        3
    }
    fn header(&self, field: usize) -> Value {
        Value::text(format!("Field{field}"))
    }
    fn value(&self, row: usize, field: usize) -> Value {
        self.reads.set(self.reads.get() + 1);
        Value::number(match field {
            0 => row as f64,
            1 => (row % 10) as f64,
            _ if self.changed && row == 0 => 99.0,
            _ => 1.0,
        })
    }
}

fn definition() -> PivotDefinition {
    PivotDefinition {
        ids: Rc::default(),
        rows: vec![0],
        columns: vec![1],
        values: vec![PivotValue {
            field: 2,
            aggregation: Aggregation::Sum,
            name: None,
            measure: None,
            show_as: None,
        }],
        filters: Vec::new(),
        date_filters: Vec::new(),
        label_filters: Vec::new(),
        value_filters: Vec::new(),
        row_descending: vec![false],
        column_descending: vec![false],
        row_totals: true,
        column_totals: true,
        options: OutputOptions::uniform(1, 1, Form::Tabular, false),
        groups: Vec::new(),
        calculated: Vec::new(),
        value_sorts: Vec::new(),
    }
}

/// Source reads of a one-row value edit in a source of `rows` rows.
fn singleton_edit_reads(rows: usize) -> usize {
    let mut source = Source {
        rows,
        reads: Cell::new(0),
        changed: false,
    };
    let cache = PivotCache::build(&definition(), &source).expect("valid pivot");
    let layout = cache.layout(LayoutFor::Cells).expect("bounded layout");

    source.reads.set(0);
    source.changed = true;
    let change = SourceChange {
        definition: &definition(),
        filters_changed: false,
        headers_changed: false,
        rows: &mut vec![0],
    };
    let updated = cache.update(change, &source).expect("a kept cache");

    let offsets = updated
        .cache
        .changed_offsets(&layout, &updated.changes)
        .expect("unchanged axes retain layout");
    assert!(offsets
        .iter()
        .any(|&offset| updated.cache.cell(&layout, offset) == Value::number(99.0)));
    source.reads.get()
}

#[test]
fn singleton_value_edit_work_does_not_grow_with_rows() {
    assert_eq!(singleton_edit_reads(100), singleton_edit_reads(10_000));
}

#[test]
fn pivot_bounds_reject_too_many_groups_and_cells() {
    let source = Source {
        rows: MAX_PIVOT_GROUPS,
        reads: Cell::new(0),
        changed: false,
    };
    assert!(matches!(
        PivotCache::build(&definition(), &source),
        Err(FormulaError::Num)
    ));

    let source = Source {
        rows: 1000,
        reads: Cell::new(0),
        changed: false,
    };
    let mut definition = definition();
    definition.columns = vec![0];
    let cache = PivotCache::build(&definition, &source).expect("groups fit");
    assert!(matches!(
        cache.layout(LayoutFor::Cells),
        Err(FormulaError::Num)
    ));
}

/// The reference filter check: a scan of every value in `keep`.
fn scanned_keeps(keep: &[Value], value: &Value) -> bool {
    let Ok(part) = key_part(value) else {
        return false;
    };
    keep.iter().any(|kept| {
        key_part(kept).is_ok_and(|kept_part| kept_part == part)
            && compare_group_values(kept, value).is_eq()
    })
}

#[test]
fn bucketed_filter_keeps_the_rows_a_keep_list_scan_keeps() {
    let values = [
        Value::Blank,
        Value::Number(0.0),
        Value::Number(-0.0),
        Value::Number(1.0),
        Value::Number(2.5),
        Value::Number(f64::INFINITY),
        Value::text(""),
        Value::text("apple"),
        Value::text("APPLE"),
        Value::text("Banana"),
        Value::text("ΣΑΣ"),
        Value::text("σας"),
        Value::Bool(false),
        Value::Bool(true),
        Value::Error(FormulaError::DivZero),
    ];
    let keep_lists = [
        Vec::new(),
        values.to_vec(),
        vec![Value::Blank],
        vec![Value::Number(0.0)],
        vec![Value::Number(-0.0)],
        vec![Value::Bool(false)],
        vec![Value::text("")],
        vec![Value::text("Apple")],
        vec![Value::text("ΣΑΣ")],
        vec![
            Value::Error(FormulaError::DivZero),
            Value::Number(f64::INFINITY),
        ],
        vec![Value::Number(1.0), Value::text("BANANA"), Value::Bool(true)],
    ];

    let mut folded = String::new();
    for keep in keep_lists {
        let filter = PivotFilter::new(0, keep.clone());
        for value in &values {
            assert_eq!(
                filter.keeps(value, &mut folded),
                scanned_keeps(&keep, value),
                "keep {keep:?}, value {value:?}"
            );
        }
    }

    let apple = PivotFilter::new(0, vec![Value::text("Apple")]);
    assert!(apple.keeps(&Value::text("APPLE"), &mut folded));
    let zero = PivotFilter::new(0, vec![Value::Number(0.0)]);
    assert!(zero.keeps(&Value::Number(-0.0), &mut folded));
    let error = PivotFilter::new(0, vec![Value::Error(FormulaError::DivZero)]);
    assert!(!error.keeps(&Value::Error(FormulaError::DivZero), &mut folded));
}

/// 2^53: past it, consecutive numbers are 2 apart.
const TWO_POW_53: f64 = 9_007_199_254_740_992.0;

fn exact_sum(numbers: &[f64]) -> ExactSum {
    let mut sum = ExactSum::default();
    for &number in numbers {
        sum.add(number);
    }
    sum
}

/// Removes `numbers` and requires the empty sum to free its heap block.
fn remove_all(sum: &mut ExactSum, numbers: &[f64]) {
    for &number in numbers {
        sum.add(-number);
    }

    assert_eq!(sum.value(), 0.0);
    assert!(sum.spilled.is_none());
}

#[test]
fn exact_sum_rounds_once_past_a_rounding_tie() {
    let numbers = [1e16, 1.0, 1e-16];
    let mut sum = exact_sum(&numbers);
    assert!(sum.spilled.is_some(), "three partials do not fit inline");
    assert_eq!(sum.value(), 10_000_000_000_000_002.0);
    remove_all(&mut sum, &numbers);

    let numbers = [TWO_POW_53, 1.0, 2f64.powi(-100)];
    let mut sum = exact_sum(&numbers);
    assert_eq!(sum.value(), TWO_POW_53 + 2.0);
    remove_all(&mut sum, &numbers);
}

#[test]
fn exact_sum_removal_restores_a_cancelled_sum() {
    let mut sum = exact_sum(&[1.0, 1e100, 1.0, -1e100]);
    assert_eq!(sum.value(), 2.0);

    sum.add(-1.0);
    assert_eq!(sum.value(), 1.0);

    remove_all(&mut sum, &[1.0, 1e100, -1e100]);
}

#[test]
fn fold_case_equals_to_lowercase() {
    let mut folded = String::from("left over");
    for text in ["", "EMEA", "Desk Lamp 2", "ÉCOLE", "ΟΔΟΣ ΟΔΟΣ", "İstanbul"] {
        folded.clear();
        fold_case_into(text, &mut folded);
        assert_eq!(folded, text.to_lowercase(), "{text}");
    }
}
