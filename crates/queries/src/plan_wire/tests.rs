//! Malformed plan lanes must fail as definitions or limits, never as panics or partial plans.

use super::*;
use crate::buffers::TextParts;

fn table(strings: &[&str]) -> TextParts {
    let mut text = Vec::new();
    let mut offsets = vec![0];

    for string in strings {
        text.extend_from_slice(string.as_bytes());
        offsets.push(u32::try_from(text.len()).unwrap());
    }

    (text, offsets)
}

fn decode(codes: &[u32], numbers: &[f64], strings: &[&str]) -> Result<Plan, Diagnostic> {
    let (text, offsets) = table(strings);

    decode_plan(
        PlanWire {
            codes,
            numbers,
            text: &text,
            offsets: &offsets,
        },
        &Limits::default(),
    )
}

const STRINGS: [&str; 4] = ["value", "Total", "right", "Value"];

#[test]
fn truncated_padded_or_unknown_codes_are_definition_failures() {
    let valid = [1, STEP_SELECT, 1, 0];

    assert!(decode(&valid, &[], &STRINGS).is_ok());

    for codes in [
        &valid[..3],
        &[1, STEP_SELECT, 1, 0, 0][..],
        &[1, 99][..],
        &[1, STEP_SELECT, 1, 9][..],
        &[1, STEP_SELECT, u32::MAX - 1, 0][..],
        &[1, STEP_CHANGE_TYPE, 0, 99, 1][..],
        &[1, STEP_JOIN, 2, 0, 0][..],
        &[1, STEP_FILTER, PREDICATE_COMPARE, 0, 7, LITERAL_NULL][..],
        &[1, STEP_FILTER, PREDICATE_COMPARE, 0, 1, LITERAL_NUMBER, 1][..],
    ] {
        assert_eq!(
            decode(codes, &[1.0], &STRINGS).unwrap_err().code,
            "definition",
            "{codes:?}"
        );
    }
}

#[test]
fn non_finite_literals_and_deep_predicates_are_rejected() {
    let compare = [1, STEP_FILTER, PREDICATE_COMPARE, 0, 1, LITERAL_NUMBER, 0];

    for number in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert_eq!(
            decode(&compare, &[number], &STRINGS).unwrap_err().code,
            "definition"
        );
    }

    let mut deep = vec![1, STEP_FILTER];
    deep.extend(std::iter::repeat_n(PREDICATE_NOT, MAX_PREDICATE_DEPTH));
    deep.extend([PREDICATE_IS_NULL, 0]);

    assert_eq!(decode(&deep, &[], &STRINGS).unwrap_err().code, "limit");
}

#[test]
fn step_count_respects_the_execution_step_limit() {
    let (text, offsets) = table(&STRINGS);
    let limits = Limits {
        max_steps: 1,
        ..Limits::default()
    };
    let wire = PlanWire {
        codes: &[2, STEP_SELECT, 1, 0, STEP_SELECT, 1, 0],
        numbers: &[],
        text: &text,
        offsets: &offsets,
    };

    assert_eq!(decode_plan(wire, &limits).unwrap_err().code, "limit");
}
