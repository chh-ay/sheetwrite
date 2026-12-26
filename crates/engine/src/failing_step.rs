//! Lets a test make one step of an edit fail that otherwise fails only without memory.

use std::cell::RefCell;

#[derive(Default)]
struct Plan {
    steps_before_the_failure: Option<usize>,
    failed_at: Option<&'static str>,
}

thread_local! {
    static PLAN: RefCell<Plan> = RefCell::default();
}

/// Each step that can fail asks this. It says yes once.
pub(crate) fn fails_now(step: &'static str) -> bool {
    PLAN.with_borrow_mut(|plan| match plan.steps_before_the_failure {
        Some(0) => {
            *plan = Plan {
                steps_before_the_failure: None,
                failed_at: Some(step),
            };
            true
        }
        Some(count) => {
            plan.steps_before_the_failure = Some(count - 1);
            false
        }
        None => false,
    })
}

/// Runs `edit` while its step number `failing_step` fails. The second value names that step, or is
/// `None` when the edit has fewer steps.
pub(crate) fn with_failing_step<T>(
    failing_step: usize,
    edit: impl FnOnce() -> T,
) -> (T, Option<&'static str>) {
    PLAN.set(Plan {
        steps_before_the_failure: Some(failing_step),
        failed_at: None,
    });
    let answer = edit();
    (answer, PLAN.take().failed_at)
}
