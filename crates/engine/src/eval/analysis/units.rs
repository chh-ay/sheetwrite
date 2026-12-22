//! `CONVERT(number, from_unit, to_unit)`: measurement units in Excel's 13
//! unit groups.
//!
//! Each factor is the unit's value in its group's SI unit, from the unit's
//! definition: the international foot and pound, the U.S. survey foot, the
//! IT calorie and BTU, the Julian year and the exact 2019 SI electronvolt.
//! The atomic mass unit has no exact definition; its factor is the CODATA
//! 2018 value. Metric units take decimal prefixes; `bit` and `byte` also
//! take binary prefixes.

use super::super::functions::{require_arity, text_arg, FuncAccumulator};
use super::arguments::number_arg;
use crate::types::{EvalResult, FormulaError, Value};

family_functions! {
    #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
    CONVERT,
}

/// Excel's unit groups. Units of different groups do not convert.
#[derive(Clone, Copy)]
enum Group {
    Mass,
    Distance,
    Time,
    Pressure,
    Force,
    Energy,
    Power,
    Magnetism,
    Temperature,
    Volume,
    Area,
    Information,
    Speed,
}

#[derive(Clone, Copy)]
enum Prefixes {
    None,
    Decimal,
    DecimalAndBinary,
}

const GROUP_MASK: u8 = 0x0f;
const PREFIX_SHIFT: u8 = 4;
const PREFIX_MASK: u8 = 0x03;
const POWER_SHIFT: u8 = 6;

/// Packs a unit's group (bits 0-3), accepted prefixes (bits 4-5) and prefix
/// power (bits 6-7). The power is 2 or 3 for square and cubic metric units,
/// whose prefix is squared or cubed: `km2` is 1E6 `m2`.
const fn kind(group: Group, prefixes: Prefixes, power: u8) -> u8 {
    group as u8 | (prefixes as u8) << PREFIX_SHIFT | power << POWER_SHIFT
}

const INCH: f64 = 0.0254;
const FOOT: f64 = 0.3048;
const MILE: f64 = 1_609.344;
const NAUTICAL_MILE: f64 = 1_852.0;
const PICA_POINT: f64 = INCH / 72.0;
const LIGHT_YEAR: f64 = 9_460_730_472_580_800.0;
/// 648000 / pi astronomical units of 149,597,870,700 m.
const PARSEC: f64 = 3.085_677_581_491_367e16;
/// The U.S. survey foot, in metres.
const SURVEY_FOOT: f64 = 1_200.0 / 3_937.0;
const POUND_GRAMS: f64 = 453.592_37;
const STANDARD_GRAVITY: f64 = 9.806_65;
const POUND_FORCE: f64 = POUND_GRAMS / 1_000.0 * STANDARD_GRAVITY;
const US_GALLON: f64 = 0.003_785_411_784;
const UK_GALLON: f64 = 0.004_546_09;
const HORSEPOWER: f64 = 550.0 * FOOT * POUND_FORCE;
const ATMOSPHERE: f64 = 101_325.0;

/// Declares the units, one per line: the spelling, the group, the prefixes it
/// accepts, the power of a prefix (2 for square and 3 for cubic metric
/// units), and the value of the unit in its group's SI unit. Position `i` of
/// the three constants it builds is the unit on line `i`. The spellings are
/// one string, because a `&str` for each of them takes more bytes in the
/// package.
macro_rules! units {
    (
        $first:literal: $first_group:ident, $first_prefixes:ident, $first_power:literal, $first_factor:expr;
        $($symbol:literal: $group:ident, $prefixes:ident, $power:literal, $factor:expr;)+
    ) => {
        /// The spellings, separated by spaces.
        const UNIT_SYMBOLS: &str = concat!($first, $(" ", $symbol),+);

        /// The group, accepted prefixes and prefix power of each unit,
        /// packed by [`kind`].
        const UNIT_KINDS: &[u8] = &[
            kind(Group::$first_group, Prefixes::$first_prefixes, $first_power),
            $(kind(Group::$group, Prefixes::$prefixes, $power)),+
        ];

        /// The value of each unit in its group's SI unit.
        const UNIT_FACTORS: &[f64] = &[$first_factor, $($factor),+];
    };
}

/// The spellings in `symbols`, a list separated by single spaces.
const fn spelling_count(symbols: &str) -> usize {
    let bytes = symbols.as_bytes();
    let mut count = 1;
    let mut position = 0;
    while position < bytes.len() {
        if bytes[position] == b' ' {
            count += 1;
        }
        position += 1;
    }
    count
}

const _: () = assert!(
    spelling_count(UNIT_SYMBOLS) == UNIT_KINDS.len(),
    "a spelling with a space in it shifts every unit after it"
);

/// The factor of a temperature, which converts with an offset instead
/// ([`to_kelvin`], [`from_kelvin`]).
const TEMPERATURE: f64 = 0.0;

units! {
    "g": Mass, Decimal, 1, 1.0;
    "sg": Mass, None, 1, POUND_FORCE / FOOT * 1_000.0;
    "lbm": Mass, None, 1, POUND_GRAMS;
    "u": Mass, Decimal, 1, 1.660_539_066_60e-24;
    "ozm": Mass, None, 1, POUND_GRAMS / 16.0;
    "grain": Mass, None, 1, POUND_GRAMS / 7_000.0;
    "cwt": Mass, None, 1, POUND_GRAMS * 100.0;
    "shweight": Mass, None, 1, POUND_GRAMS * 100.0;
    "uk_cwt": Mass, None, 1, POUND_GRAMS * 112.0;
    "lcwt": Mass, None, 1, POUND_GRAMS * 112.0;
    "hweight": Mass, None, 1, POUND_GRAMS * 112.0;
    "stone": Mass, None, 1, POUND_GRAMS * 14.0;
    "ton": Mass, None, 1, POUND_GRAMS * 2_000.0;
    "uk_ton": Mass, None, 1, POUND_GRAMS * 2_240.0;
    "LTON": Mass, None, 1, POUND_GRAMS * 2_240.0;
    "brton": Mass, None, 1, POUND_GRAMS * 2_240.0;
    "m": Distance, Decimal, 1, 1.0;
    "mi": Distance, None, 1, MILE;
    "Nmi": Distance, None, 1, NAUTICAL_MILE;
    "in": Distance, None, 1, INCH;
    "ft": Distance, None, 1, FOOT;
    "yd": Distance, None, 1, 3.0 * FOOT;
    "ang": Distance, Decimal, 1, 1e-10;
    "ell": Distance, None, 1, 45.0 * INCH;
    "ly": Distance, Decimal, 1, LIGHT_YEAR;
    "parsec": Distance, Decimal, 1, PARSEC;
    "pc": Distance, Decimal, 1, PARSEC;
    "Picapt": Distance, None, 1, PICA_POINT;
    "Pica": Distance, None, 1, PICA_POINT;
    "pica": Distance, None, 1, INCH / 6.0;
    "survey_mi": Distance, None, 1, 5_280.0 * SURVEY_FOOT;
    "yr": Time, None, 1, 31_557_600.0;
    "day": Time, None, 1, 86_400.0;
    "d": Time, None, 1, 86_400.0;
    "hr": Time, None, 1, 3_600.0;
    "mn": Time, None, 1, 60.0;
    "min": Time, None, 1, 60.0;
    "sec": Time, Decimal, 1, 1.0;
    "s": Time, Decimal, 1, 1.0;
    "Pa": Pressure, Decimal, 1, 1.0;
    "p": Pressure, Decimal, 1, 1.0;
    "atm": Pressure, Decimal, 1, ATMOSPHERE;
    "at": Pressure, Decimal, 1, ATMOSPHERE;
    "mmHg": Pressure, Decimal, 1, 133.322_387_415;
    "psi": Pressure, None, 1, POUND_FORCE / (INCH * INCH);
    "Torr": Pressure, None, 1, ATMOSPHERE / 760.0;
    "N": Force, Decimal, 1, 1.0;
    "dyn": Force, Decimal, 1, 1e-5;
    "dy": Force, Decimal, 1, 1e-5;
    "lbf": Force, None, 1, POUND_FORCE;
    "J": Energy, Decimal, 1, 1.0;
    "e": Energy, Decimal, 1, 1e-7;
    "c": Energy, Decimal, 1, 4.184;
    "cal": Energy, Decimal, 1, 4.186_8;
    "eV": Energy, Decimal, 1, 1.602_176_634e-19;
    "ev": Energy, Decimal, 1, 1.602_176_634e-19;
    "HPh": Energy, None, 1, HORSEPOWER * 3_600.0;
    "hh": Energy, None, 1, HORSEPOWER * 3_600.0;
    "Wh": Energy, Decimal, 1, 3_600.0;
    "wh": Energy, Decimal, 1, 3_600.0;
    "flb": Energy, None, 1, FOOT * POUND_FORCE;
    "BTU": Energy, None, 1, 1_055.055_852_62;
    "btu": Energy, None, 1, 1_055.055_852_62;
    "HP": Power, None, 1, HORSEPOWER;
    "h": Power, None, 1, HORSEPOWER;
    "PS": Power, None, 1, 735.498_75;
    "W": Power, Decimal, 1, 1.0;
    "w": Power, Decimal, 1, 1.0;
    "T": Magnetism, Decimal, 1, 1.0;
    "ga": Magnetism, Decimal, 1, 1e-4;
    "C": Temperature, None, 1, TEMPERATURE;
    "cel": Temperature, None, 1, TEMPERATURE;
    "F": Temperature, None, 1, TEMPERATURE;
    "fah": Temperature, None, 1, TEMPERATURE;
    "K": Temperature, Decimal, 1, TEMPERATURE;
    "kel": Temperature, Decimal, 1, TEMPERATURE;
    "Rank": Temperature, None, 1, TEMPERATURE;
    "Reau": Temperature, None, 1, TEMPERATURE;
    "tsp": Volume, None, 1, US_GALLON / 768.0;
    "tspm": Volume, None, 1, 5e-6;
    "tbs": Volume, None, 1, US_GALLON / 256.0;
    "oz": Volume, None, 1, US_GALLON / 128.0;
    "cup": Volume, None, 1, US_GALLON / 16.0;
    "pt": Volume, None, 1, US_GALLON / 8.0;
    "us_pt": Volume, None, 1, US_GALLON / 8.0;
    "uk_pt": Volume, None, 1, UK_GALLON / 8.0;
    "qt": Volume, None, 1, US_GALLON / 4.0;
    "uk_qt": Volume, None, 1, UK_GALLON / 4.0;
    "gal": Volume, None, 1, US_GALLON;
    "uk_gal": Volume, None, 1, UK_GALLON;
    "l": Volume, Decimal, 1, 1e-3;
    "L": Volume, Decimal, 1, 1e-3;
    "lt": Volume, Decimal, 1, 1e-3;
    "ang3": Volume, Decimal, 3, 1e-30;
    "ang^3": Volume, Decimal, 3, 1e-30;
    "barrel": Volume, None, 1, 42.0 * US_GALLON;
    "bushel": Volume, None, 1, 0.035_239_070_166_88;
    "ft3": Volume, None, 1, FOOT * FOOT * FOOT;
    "ft^3": Volume, None, 1, FOOT * FOOT * FOOT;
    "in3": Volume, None, 1, INCH * INCH * INCH;
    "in^3": Volume, None, 1, INCH * INCH * INCH;
    "ly3": Volume, None, 1, LIGHT_YEAR * LIGHT_YEAR * LIGHT_YEAR;
    "ly^3": Volume, None, 1, LIGHT_YEAR * LIGHT_YEAR * LIGHT_YEAR;
    "m3": Volume, Decimal, 3, 1.0;
    "m^3": Volume, Decimal, 3, 1.0;
    "mi3": Volume, None, 1, MILE * MILE * MILE;
    "mi^3": Volume, None, 1, MILE * MILE * MILE;
    "yd3": Volume, None, 1, 27.0 * FOOT * FOOT * FOOT;
    "yd^3": Volume, None, 1, 27.0 * FOOT * FOOT * FOOT;
    "Nmi3": Volume, None, 1, NAUTICAL_MILE * NAUTICAL_MILE * NAUTICAL_MILE;
    "Nmi^3": Volume, None, 1, NAUTICAL_MILE * NAUTICAL_MILE * NAUTICAL_MILE;
    "Picapt3": Volume, None, 1, PICA_POINT * PICA_POINT * PICA_POINT;
    "Picapt^3": Volume, None, 1, PICA_POINT * PICA_POINT * PICA_POINT;
    "Pica3": Volume, None, 1, PICA_POINT * PICA_POINT * PICA_POINT;
    "Pica^3": Volume, None, 1, PICA_POINT * PICA_POINT * PICA_POINT;
    "GRT": Volume, None, 1, 100.0 * FOOT * FOOT * FOOT;
    "regton": Volume, None, 1, 100.0 * FOOT * FOOT * FOOT;
    "MTON": Volume, None, 1, 40.0 * FOOT * FOOT * FOOT;
    "uk_acre": Area, None, 1, 4_840.0 * 9.0 * FOOT * FOOT;
    "us_acre": Area, None, 1, 43_560.0 * SURVEY_FOOT * SURVEY_FOOT;
    "ang2": Area, Decimal, 2, 1e-20;
    "ang^2": Area, Decimal, 2, 1e-20;
    "ar": Area, Decimal, 1, 100.0;
    "ft2": Area, None, 1, FOOT * FOOT;
    "ft^2": Area, None, 1, FOOT * FOOT;
    "ha": Area, None, 1, 10_000.0;
    "in2": Area, None, 1, INCH * INCH;
    "in^2": Area, None, 1, INCH * INCH;
    "ly2": Area, None, 1, LIGHT_YEAR * LIGHT_YEAR;
    "ly^2": Area, None, 1, LIGHT_YEAR * LIGHT_YEAR;
    "m2": Area, Decimal, 2, 1.0;
    "m^2": Area, Decimal, 2, 1.0;
    "Morgen": Area, None, 1, 2_500.0;
    "mi2": Area, None, 1, MILE * MILE;
    "mi^2": Area, None, 1, MILE * MILE;
    "Nmi2": Area, None, 1, NAUTICAL_MILE * NAUTICAL_MILE;
    "Nmi^2": Area, None, 1, NAUTICAL_MILE * NAUTICAL_MILE;
    "Picapt2": Area, None, 1, PICA_POINT * PICA_POINT;
    "Picapt^2": Area, None, 1, PICA_POINT * PICA_POINT;
    "Pica2": Area, None, 1, PICA_POINT * PICA_POINT;
    "Pica^2": Area, None, 1, PICA_POINT * PICA_POINT;
    "yd2": Area, None, 1, 9.0 * FOOT * FOOT;
    "yd^2": Area, None, 1, 9.0 * FOOT * FOOT;
    "bit": Information, DecimalAndBinary, 1, 1.0;
    "byte": Information, DecimalAndBinary, 1, 8.0;
    "admkn": Speed, None, 1, 6_080.0 * FOOT / 3_600.0;
    "kn": Speed, None, 1, NAUTICAL_MILE / 3_600.0;
    "m/h": Speed, Decimal, 1, 1.0 / 3_600.0;
    "m/hr": Speed, Decimal, 1, 1.0 / 3_600.0;
    "m/s": Speed, Decimal, 1, 1.0;
    "m/sec": Speed, Decimal, 1, 1.0;
    "mph": Speed, None, 1, MILE / 3_600.0;
}

const DECIMAL_PREFIXES: &[(&str, f64)] = &[
    ("Y", 1e24),
    ("Z", 1e21),
    ("E", 1e18),
    ("P", 1e15),
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("da", 1e1),
    ("e", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
    ("f", 1e-15),
    ("a", 1e-18),
    ("z", 1e-21),
    ("y", 1e-24),
];

// Powers of 1024, multiplied at compile time: written out, the largest have
// more digits than an `f64` keeps, although each is exact.
const KIBI: f64 = 1_024.0;
const MEBI: f64 = KIBI * KIBI;
const GIBI: f64 = MEBI * KIBI;
const TEBI: f64 = GIBI * KIBI;
const PEBI: f64 = TEBI * KIBI;
const EXBI: f64 = PEBI * KIBI;
const ZEBI: f64 = EXBI * KIBI;
const YOBI: f64 = ZEBI * KIBI;

const BINARY_PREFIXES: &[(&str, f64)] = &[
    ("Yi", YOBI),
    ("Zi", ZEBI),
    ("Ei", EXBI),
    ("Pi", PEBI),
    ("Ti", TEBI),
    ("Gi", GIBI),
    ("Mi", MEBI),
    ("ki", KIBI),
];

/// Kelvins at 0 degrees Celsius.
const CELSIUS_ZERO: f64 = 273.15;
/// Fahrenheit and Rankine degrees per Celsius degree.
const FAHRENHEIT_SCALE: f64 = 1.8;
const FAHRENHEIT_ZERO: f64 = 32.0;
/// Reaumur degrees per Celsius degree.
const REAUMUR_SCALE: f64 = 0.8;

/// A unit spelling with its prefix multiplier.
struct Resolved {
    symbol: &'static str,
    kind: u8,
    factor: f64,
    scale: f64,
}

impl Resolved {
    const fn group(&self) -> u8 {
        self.kind & GROUP_MASK
    }
}

pub(crate) fn evaluate(_: Function, values: &FuncAccumulator) -> EvalResult {
    convert(values).map_or_else(Value::Error, Value::number)
}

fn convert(values: &FuncAccumulator) -> Result<f64, FormulaError> {
    require_arity(values, 3, 3)?;
    let number = number_arg(values, 0, None)?;
    let from = resolve(&text_arg(values, 1, None)?).ok_or(FormulaError::Na)?;
    let to = resolve(&text_arg(values, 2, None)?).ok_or(FormulaError::Na)?;

    if from.group() != to.group() {
        return Err(FormulaError::Na);
    }

    if from.group() == Group::Temperature as u8 {
        let kelvins = to_kelvin(number * from.scale, from.symbol);

        return Ok(from_kelvin(kelvins, to.symbol) / to.scale);
    }

    Ok(number * (from.factor * from.scale) / (to.factor * to.scale))
}

/// The unit for an exact spelling, or a prefix followed by a unit that
/// accepts it. Spellings are case-sensitive.
fn resolve(spelling: &str) -> Option<Resolved> {
    if let Some(unit) = find(spelling, 1.0) {
        return Some(unit);
    }

    let binary = BINARY_PREFIXES.iter().find_map(|&(prefix, multiplier)| {
        let unit = find(spelling.strip_prefix(prefix)?, multiplier)?;
        let prefixes = unit.kind >> PREFIX_SHIFT & PREFIX_MASK;

        (prefixes == Prefixes::DecimalAndBinary as u8).then_some(unit)
    });

    binary.or_else(|| {
        DECIMAL_PREFIXES.iter().find_map(|&(prefix, multiplier)| {
            let mut unit = find(spelling.strip_prefix(prefix)?, 1.0)?;
            let prefixes = unit.kind >> PREFIX_SHIFT & PREFIX_MASK;

            if prefixes == Prefixes::None as u8 {
                return None;
            }

            unit.scale = multiplier.powi(i32::from(unit.kind >> POWER_SHIFT));

            Some(unit)
        })
    })
}

fn find(symbol: &str, scale: f64) -> Option<Resolved> {
    let (index, known) = UNIT_SYMBOLS
        .split(' ')
        .enumerate()
        .find(|&(_, candidate)| candidate == symbol)?;

    Some(Resolved {
        symbol: known,
        kind: UNIT_KINDS[index],
        factor: UNIT_FACTORS[index],
        scale,
    })
}

/// Converting through Celsius keeps exact results such as 68 F = 20 C.
fn to_kelvin(degrees: f64, symbol: &str) -> f64 {
    let celsius = match symbol {
        "F" | "fah" => (degrees - FAHRENHEIT_ZERO) / FAHRENHEIT_SCALE,
        "K" | "kel" => degrees - CELSIUS_ZERO,
        "Rank" => degrees / FAHRENHEIT_SCALE - CELSIUS_ZERO,
        "Reau" => degrees / REAUMUR_SCALE,
        _ => degrees,
    };

    celsius + CELSIUS_ZERO
}

fn from_kelvin(kelvins: f64, symbol: &str) -> f64 {
    let celsius = kelvins - CELSIUS_ZERO;

    match symbol {
        "F" | "fah" => celsius * FAHRENHEIT_SCALE + FAHRENHEIT_ZERO,
        "K" | "kel" => kelvins,
        "Rank" => kelvins * FAHRENHEIT_SCALE,
        "Reau" => celsius * REAUMUR_SCALE,
        _ => celsius,
    }
}
