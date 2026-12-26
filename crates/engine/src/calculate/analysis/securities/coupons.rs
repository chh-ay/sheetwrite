use crate::calculate::day_count::days_360_us;
use crate::calculate::day_count::Basis;
use crate::calculate::day_count::Date;
use crate::calculate::day_count::MONTHS_PER_YEAR;
use crate::convert::div_floor_nonnegative;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Coupons {
    pub(crate) previous: Date,
    pub(crate) settlement: Date,
    pub(crate) next: Date,
    pub(crate) remaining: f64,
}

impl Coupons {
    /// Each date is a whole number of periods before maturity, so August 30 follows February 28. A
    /// maturity on the last day of a month keeps every coupon date on the last day of its month
    /// (verified in Excel 16.0.20625).
    pub(crate) fn find(settlement: Date, maturity: Date, frequency: f64) -> Self {
        let months = period_months(frequency);
        let is_month_end = maturity.is_last_day_of_month();
        let date = |periods: i64| maturity.add_months(-periods * months, is_month_end);

        let mut remaining = div_floor_nonnegative(settlement.months_until(maturity), months);

        // In the settlement month itself, the coupon date can still be ahead.
        if date(remaining) > settlement {
            remaining += 1;
        }

        Self {
            previous: date(remaining),
            settlement,
            next: date(remaining - 1),
            remaining: remaining as f64,
        }
    }

    /// When the previous coupon date falls before serial 0, the coupon count and the bond functions
    /// that need it are #NUM! (verified in Excel 16.0.20625).
    pub(crate) fn starts_before_excel_dates(self) -> bool {
        self.previous < Date::DAY_ZERO
    }

    /// The date is no earlier than serial 0.
    pub(crate) fn excel_previous(self) -> Date {
        self.previous.max(Date::DAY_ZERO)
    }

    /// COUPDAYS takes the same day of the month as the previous date, not the month's last day
    /// (verified in Excel 16.0.20625).
    pub(crate) fn same_day_next(self) -> Date {
        self.previous
            .add_months(self.previous.months_until(self.next), false)
    }

    pub(crate) fn days_before_settlement(self, basis: Basis) -> f64 {
        basis.days(self.previous, self.settlement)
    }

    /// The US 30/360 rule counts the whole period with both dates changed, so this is not always
    /// `days(settlement, next)`.
    pub(crate) fn days_after_settlement(self, basis: Basis) -> f64 {
        match basis {
            Basis::UsThirty => {
                days_360_us(self.previous, self.next, true) - self.days_before_settlement(basis)
            }
            Basis::ActualActual | Basis::Actual360 | Basis::Actual365 | Basis::EuropeanThirty => {
                basis.days(self.settlement, self.next)
            }
        }
    }
}

pub(crate) const fn period_months(frequency: f64) -> i64 {
    div_floor_nonnegative(MONTHS_PER_YEAR, frequency as i64)
}
