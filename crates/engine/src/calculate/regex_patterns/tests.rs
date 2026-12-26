use super::*;

/// Takes `steps` of those `extra` lends for an empty text, and gives how
/// many there were.
fn take(extra: &mut ExtraSteps, steps: usize) -> usize {
    extra.lend("", |left| {
        let lent = *left;
        *left = lent.saturating_sub(steps);
        lent
    })
}

/// A filled column of slow patterns took minutes when each call had steps
/// of its own.
#[test]
fn all_calls_of_a_recalculation_share_the_extra_steps() {
    let mut extra = ExtraSteps::default();
    let call_max = STEPS_PER_BYTE + EXTRA_STEPS_PER_CALL;
    assert_eq!(take(&mut extra, STEPS_PER_BYTE), call_max);
    assert_eq!(extra.taken, 0, "an ordinary pattern takes no extra steps");

    for _ in 0..EXTRA_STEPS_PER_RECALCULATION.div_ceil(EXTRA_STEPS_PER_CALL) {
        assert_eq!(take(&mut extra, usize::MAX), call_max);
    }

    assert_eq!(take(&mut extra, usize::MAX), STEPS_PER_BYTE);
}

/// Thousands of formulas, each with a large pattern of its own, filled
/// the memory of the engine.
#[test]
fn patterns_keep_programs_only_up_to_a_limit() {
    let mut index = PatternIndex::default();
    let mut extra = ExtraSteps::default();
    let mut keep = |count: usize| {
        let pattern = index.shared(&format!("a{{{count}}}"));
        let compiled = build_regex(pattern.text(), false, &mut extra);
        pattern.keep(false, &compiled);
        assert!(compiled.is_ok(), "a{{{count}}}");
        pattern
    };

    let mut large: Vec<_> = (50_000..50_030).map(&mut keep).collect();
    let kept = large.iter().filter(|pattern| pattern.kept(false).is_some());
    assert_eq!(
        kept.count(),
        20,
        "a program has a little over 50,000 states"
    );

    // A formula that is deleted makes room again.
    large.clear();
    assert!(keep(50_001).kept(false).is_some());
}
