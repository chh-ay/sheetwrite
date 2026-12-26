use std::ffi::OsString;
use std::fmt;
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use sheetwrite_base::number::number_conversion::f64_from_i64;
use sheetwrite_engine::host::ChosenClock;
use sheetwrite_engine::host::Clock;
use sheetwrite_engine::host::ClockConflict;

const MILLISECONDS_PER_DAY: f64 = 86_400_000.0;
const MILLISECONDS_PER_SECOND: i64 = 1000;
const UNIX_EPOCH: DateTime = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);
/// The date number of 1970-01-01.
const UNIX_EPOCH_SERIAL: f64 = 25_569.0;

/// A date and time on the wall clock, without a time zone, as Excel's `NOW` gives it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment(DateTime);

impl Moment {
    /// In the zone of `TZ` or else of the machine. When that zone isn't found, the time is UTC and
    /// the second value names what is missing.
    pub(crate) fn of_this_machine() -> (Self, Option<MissingZone>) {
        let (zone, missing) = match TimeZone::try_system() {
            Ok(zone) => (zone, None),
            Err(_) => (TimeZone::UTC, Some(MissingZone(std::env::var_os("TZ")))),
        };

        (Self(zone.to_datetime(Timestamp::now())), missing)
    }

    pub(crate) fn serial(self) -> f64 {
        self.milliseconds() / MILLISECONDS_PER_DAY + UNIX_EPOCH_SERIAL
    }

    /// Counted from 1970 as if the wall clock showed UTC, which is how the engine takes it.
    fn milliseconds(self) -> f64 {
        // Not as a `Timestamp`, which ends more than a day before the last date.
        let elapsed = self.0.duration_since(UNIX_EPOCH);
        let whole_seconds = elapsed.as_secs() * MILLISECONDS_PER_SECOND;
        f64_from_i64(whole_seconds + i64::from(elapsed.subsec_millis()))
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

/// The value of `TZ`, or `None` when the machine's own zone wasn't found.
#[derive(Debug)]
pub(crate) struct MissingZone(Option<OsString>);

impl fmt::Display for MissingZone {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(name) => write!(formatter, "The time zone {} from TZ", name.display())?,
            None => formatter.write_str("The time zone of this machine")?,
        }

        formatter.write_str(" wasn't found, so NOW and TODAY use UTC.")
    }
}

/// The bits of the time in milliseconds.
static MOMENT: AtomicU64 = AtomicU64::new(0);
static CLOCK: Clock = Clock::new(|| f64::from_bits(MOMENT.load(Ordering::Relaxed)));

/// Stops the engine's clock at `moment`. A process has one clock, so two commands of one process
/// can't run at the same time.
pub(crate) fn stop_clock_at(moment: Moment) -> Result<ChosenClock, ClockConflict> {
    MOMENT.store(moment.milliseconds().to_bits(), Ordering::Relaxed);
    ChosenClock::choose(&CLOCK)
}
