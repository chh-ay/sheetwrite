//! The clock behind TODAY, NOW and dates typed without a year. There is one
//! per process, because the code that reads `Jan 15` as text has no store.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct Clock {
    unix_milliseconds: fn() -> f64,
}

impl Clock {
    pub const fn new(unix_milliseconds: fn() -> f64) -> Self {
        Self { unix_milliseconds }
    }
}

/// Panics when read in a browser, where WebAssembly has no system clock.
pub static SYSTEM_CLOCK: Clock = Clock::new(system_milliseconds);

fn system_milliseconds() -> f64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.map_or(0, |since_epoch| since_epoch.as_millis()) as f64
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

pub(crate) fn unix_milliseconds() -> f64 {
    // Only a store's work reads the time, and every store holds a chosen clock.
    let clock = CHOSEN.get();
    clock.map_or(0.0, |chosen| (chosen.unix_milliseconds)())
}
