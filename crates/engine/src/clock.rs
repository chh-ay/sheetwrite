//! The clock behind TODAY, NOW and dates typed without a year. There is one
//! per process, because the code that reads `Jan 15` as text has no store.

use std::sync::OnceLock;

#[derive(Debug)]
pub struct Clock {
    local_milliseconds: fn() -> f64,
}

impl Clock {
    /// `local_milliseconds` reads the user's wall clock: the milliseconds from
    /// 1970-01-01 00:00 on that clock to what it shows now. That is Unix time plus
    /// the offset from UTC that holds at this moment. The engine knows no time zone.
    pub const fn new(local_milliseconds: fn() -> f64) -> Self {
        Self { local_milliseconds }
    }
}

static CHOSEN: OnceLock<&'static Clock> = OnceLock::new();

/// Proof that the host chose its clock.
#[derive(Clone, Copy, Debug)]
pub struct ChosenClock(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockConflict;

impl std::fmt::Display for ClockConflict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("the engine already reads another clock; choose one clock per process")
    }
}

impl std::error::Error for ClockConflict {}

impl ChosenClock {
    /// Fails when the process already reads another clock. Two clocks are the
    /// same when they are the same `static`.
    pub fn choose(clock: &'static Clock) -> Result<Self, ClockConflict> {
        let chosen = *CHOSEN.get_or_init(|| clock);

        if std::ptr::eq(chosen, clock) {
            Ok(Self(()))
        } else {
            Err(ClockConflict)
        }
    }
}

pub(crate) fn local_milliseconds() -> f64 {
    // Only a store's work reads the time, and every store holds a chosen clock.
    let clock = CHOSEN.get();
    clock.map_or(0.0, |chosen| (chosen.local_milliseconds)())
}
