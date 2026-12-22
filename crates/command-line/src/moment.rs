use std::fmt;
use std::str::FromStr;
use std::sync::OnceLock;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Zoned;
use sheetwrite_base::number_conversion::f64_from_i64;
use sheetwrite_engine::{ChosenClock, Clock, ClockConflict};

const MILLISECONDS_PER_DAY: f64 = 86_400_000.0;
/// The date number of 1970-01-01.
const UNIX_EPOCH_SERIAL: f64 = 25_569.0;

/// A date and time on the wall clock, without a time zone, as Excel's `NOW` gives it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment(DateTime);

impl Moment {
    pub(crate) fn of_this_machine() -> Self {
        Self(Zoned::now().datetime())
    }

    pub(crate) fn serial(self) -> f64 {
        self.milliseconds() / MILLISECONDS_PER_DAY + UNIX_EPOCH_SERIAL
    }

    /// Counted from 1970 as if the wall clock showed UTC, which is how the engine takes it.
    fn milliseconds(self) -> f64 {
        let as_utc = TimeZone::UTC.to_timestamp(self.0);
        as_utc.map_or(0.0, |instant| f64_from_i64(instant.as_millisecond()))
    }
}

impl FromStr for Moment {
    type Err = jiff::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Self)
    }
}

impl fmt::Display for Moment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

static MOMENT: OnceLock<f64> = OnceLock::new();
static CLOCK: Clock = Clock::new(|| MOMENT.get().copied().unwrap_or_default());

/// Stops the engine's clock at `moment`. A process has one clock, so a later call keeps the first
/// moment.
pub(crate) fn stop_clock_at(moment: Moment) -> Result<ChosenClock, ClockConflict> {
    MOMENT.get_or_init(|| moment.milliseconds());
    ChosenClock::choose(&CLOCK)
}
