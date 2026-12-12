//! How the labels of a `PIVOTBY` row map to the labels a pivot table shows,
//! for the tests that hold a pivot and the formula side by side.

/// A pivot label as `PIVOTBY` shows it: the pivot's "Grand Total" is
/// `PIVOTBY`'s `Total`.
pub(super) fn as_pivotby(label: Option<String>) -> Option<String> {
    label.map(|text| {
        if text == "Grand Total" {
            "Total".into()
        } else {
            text
        }
    })
}

/// Where a `PIVOTBY` row's total label sits: 0 for the grand total (`Total`,
/// or `Grand Total` beside subtotals), the first empty label column for a
/// key's subtotal (Excel leaves the levels below the key empty), or `None`
/// for a leaf.
fn total_level(formula: &[Option<String>]) -> Option<usize> {
    if matches!(
        formula.first().and_then(Option::as_deref),
        Some("Total" | "Grand Total")
    ) {
        return Some(0);
    }
    formula.iter().position(Option::is_none)
}

/// The compact label that a `PIVOTBY` row shows across its label columns:
/// `Total` for the grand total, the key for its subtotal, the last key for a
/// leaf.
pub(super) fn compact_label(formula: &[Option<String>]) -> Option<String> {
    match total_level(formula) {
        Some(0) => Some("Total".into()),
        Some(level) => formula[level - 1].clone(),
        None => formula.last().cloned().flatten(),
    }
}

/// The tabular labels Excel shows for a `PIVOTBY` row: an outer key only on
/// the first row of its block, and "<key> Total" in the key's own column
/// for its subtotal. `previous` holds the last leaf row's keys.
pub(super) fn tabular_labels(
    formula: &[Option<String>],
    previous: &mut Vec<Option<String>>,
) -> Vec<Option<String>> {
    let mut labels = vec![None; formula.len()];
    match total_level(formula) {
        Some(0) => labels[0] = Some("Total".into()),
        Some(level) => {
            let key = formula[level - 1].as_deref().unwrap_or_default();
            labels[level - 1] = Some(format!("{key} Total"));
        }
        None => {
            for column in 0..formula.len() {
                let starts_block = previous.get(..=column) != Some(&formula[..=column]);
                if starts_block || column + 1 == formula.len() {
                    labels[column].clone_from(&formula[column]);
                }
            }
            *previous = formula.to_vec();
        }
    }
    labels
}
