//! The parts of the engine that load on demand.

/// A family's module; its value is its bit in the resident and pending masks.
/// Bit 10 is the XLSX formula conversion, whose exports only `@sheetwrite/xlsx`
/// calls; it loads that family before it converts, so the engine never asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Module {
    Stats = 0,
    Finance = 1,
    Engineering = 2,
    Math = 3,
    Array = 4,
    Lambda = 5,
    Text = 6,
    Dates = 7,
    Database = 8,
    Pivot = 9,
    /// DAX: the measures of model pivots.
    Dax = 13,
    /// `FORECAST.ETS` and its interval, seasonality and statistics.
    Forecast = 14,
}

impl Module {
    #[expect(
        clippy::as_conversions,
        reason = "a fieldless enum's discriminant needs `as`, and the variants run 0 to 14"
    )]
    pub(crate) const fn bit(self) -> u32 {
        1 << self as u32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ModuleSet(u32);

impl ModuleSet {
    pub(crate) const fn insert(&mut self, module: Module) {
        self.0 |= module.bit();
    }

    pub(crate) const fn bits(self) -> u32 {
        self.0
    }
}
