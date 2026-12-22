//! Built-in function names: the `Func` registry and name lookup.

use super::*;
use crate::eval::ValueArgs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Func {
    Sum,
    Average,
    Min,
    Max,
    Count,
    If,
    Abs,
    Round,
    Sqrt,
    Mod,
    And,
    Or,
    Not,
    Floor,
    Ceiling,
    Int,
    Trunc,
    Sign,
    Pi,
    IfError,
    IfNa,
    Ifs,
    Switch,
    Xor,
    True,
    False,
    IsBlank,
    IsNumber,
    IsText,
    IsLogical,
    IsError,
    IsErr,
    IsNa,
    Type,
    /// `N`: a value as a number.
    ToNumber,
    /// `T`: a value as text.
    ToText,
    CountA,
    Len,
    Left,
    Right,
    Mid,
    Concat,
    Concatenate,
    Upper,
    Lower,
    Trim,
    Text,
    Exact,
    Date,
    DateValue,
    Day,
    Month,
    Year,
    Today,
    Now,
    CountIf,
    CountIfs,
    SumIf,
    SumIfs,
    AverageIf,
    AverageIfs,
    Index,
    Match,
    VLookup,
    HLookup,
    XLookup,
    Na,
    Filter,
    Sort,
    Unique,
    Let,
    Product,
    SumProduct,
    Power,
    Exp,
    Ln,
    Log,
    Log10,
    RoundUp,
    RoundDown,
    MRound,
    Even,
    Odd,
    Quotient,
    Gcd,
    Lcm,
    Subtotal,
    TextJoin,
    Substitute,
    Replace,
    Find,
    Search,
    Value,
    Clean,
    Rept,
    Char,
    Code,
    UniChar,
    Unicode,
    Proper,
    NumberValue,
    Time,
    TimeValue,
    Hour,
    Minute,
    Second,
    Days,
    EDate,
    EOMonth,
    Weekday,
    WeekNum,
    Workday,
    NetworkDays,
    YearFrac,
    Days360,
    Median,
    ModeSngl,
    Large,
    Small,
    RankEq,
    PercentileInc,
    QuartileInc,
    StdevS,
    StdevP,
    VarS,
    VarP,
    GeoMean,
    Correl,
    CovarianceS,
    CovarianceP,
    CountBlank,
    MaxIfs,
    MinIfs,
    XMatch,
    Choose,
    Row,
    Rows,
    Column,
    Columns,
    Address,
    Transpose,
    Sequence,
    Take,
    Drop,
    ChooseCols,
    ChooseRows,
    Pv,
    Fv,
    Pmt,
    Npv,
    Irr,
    Rate,
    Ipmt,
    Ppmt,
    Rand,
    RandBetween,
    FormulaText,
    IsFormula,
    Hyperlink,
    Cell,
    Offset,
    Indirect,
    Areas,
    Lookup,
    TrimRange,
    ErrorType,
    Info,
    IsEven,
    IsNonText,
    IsOdd,
    IsRef,
    Sheet,
    Sheets,
    AverageA,
    MaxA,
    MinA,
    StdevA,
    StdevPA,
    VarA,
    VarPA,
    Acos,
    Acosh,
    Acot,
    Acoth,
    Arabic,
    Asin,
    Asinh,
    Atan,
    Atan2,
    Atanh,
    Base,
    CeilingPrecise,
    Cos,
    Cosh,
    Cot,
    Coth,
    Csc,
    Csch,
    Decimal,
    Degrees,
    FloorPrecise,
    IsoCeiling,
    Radians,
    Roman,
    Sec,
    Sech,
    Sin,
    Sinh,
    Tan,
    Tanh,
    /// `A1#`: the current spill of the anchor cell. Only `#` after a cell
    /// reference makes it; the name is not in the function table.
    AnchorArray,
    /// `(A1:B2,D1)`: the union of the references inside parentheses that do
    /// not belong to a call. Only that comma makes it; the name is not in the
    /// function table.
    Union,
    /// `A1:C3 B2:D4`: the cells that every reference covers. Only a space
    /// between two references makes it; the name is not in the function table.
    Intersect,
    /// `@A1:A10`: implicit intersection, one value from a range or array.
    /// Only `@` makes it; XLSX files write it as `_xlfn.SINGLE`, and the name
    /// is not in the function table.
    Single,
    /// `A1:A2:A3` or `A1:INDEX(B1:B9,3)`: the range operator between
    /// references that are not the two ends of one written range, giving the
    /// smallest range that covers them all. Its operands are listed flat,
    /// since the bounding range does not depend on their grouping. Only `:`
    /// makes it; XLSX files write it as it is typed, and the name is not in
    /// the function table.
    RangeOp,
    /// `A1:.B9`, `A1.:B9` or `A1.:.B9`: a written range without its blank
    /// edges. Only those operators make it; XLSX files write it as
    /// `_xlfn._TRO_TRAILING`, `_xlfn._TRO_LEADING` or `_xlfn._TRO_ALL`, and
    /// the name is not in the function table.
    TrimRef(TrimEdges),
    #[cfg(feature = "analysis")]
    Analysis(u16),
}

/// Which blank edges a trim reference leaves out of its range: the rows and
/// columns before the first value, after the last one, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrimEdges {
    /// `A1.:B9`, stored as `_xlfn._TRO_LEADING(A1:B9)`.
    Leading,
    /// `A1:.B9`, stored as `_xlfn._TRO_TRAILING(A1:B9)`.
    Trailing,
    /// `A1.:.B9`, stored as `_xlfn._TRO_ALL(A1:B9)`.
    Both,
}

impl TrimEdges {
    pub(crate) const fn leading(self) -> bool {
        matches!(self, Self::Leading | Self::Both)
    }

    pub(crate) const fn trailing(self) -> bool {
        matches!(self, Self::Trailing | Self::Both)
    }

    /// The operator as a formula writes it between the range's two ends.
    pub(crate) const fn operator(self) -> &'static str {
        match self {
            Self::Leading => ".:",
            Self::Trailing => ":.",
            Self::Both => ".:.",
        }
    }

    /// The name of the function XLSX files store the reference as, without
    /// its `_xlfn.` prefix.
    pub(crate) const fn excel_name(self) -> &'static str {
        match self {
            Self::Leading => "_TRO_LEADING",
            Self::Trailing => "_TRO_TRAILING",
            Self::Both => "_TRO_ALL",
        }
    }
}

impl Func {
    /// Whether a call draws from the store's random generator: each call
    /// gives a new value, so it is volatile and never previewed.
    pub(crate) const fn draws_random(self) -> bool {
        #[cfg(feature = "analysis")]
        if matches!(self, Self::Analysis(crate::eval::analysis::RANDARRAY_ID)) {
            return true;
        }
        matches!(self, Self::Rand | Self::RandBetween)
    }
}

const fn ascii_upper(byte: u8) -> u8 {
    if byte >= b'a' && byte <= b'z' {
        byte - (b'a' - b'A')
    } else {
        byte
    }
}

/// How a registered upper-case function name sorts against `input`, a name
/// in any letter case: by length, then byte by byte as upper case.
pub(super) fn registered_name_cmp(registered: &str, input: &str) -> Ordering {
    let length_order = registered.len().cmp(&input.len());

    if length_order != Ordering::Equal {
        return length_order;
    }

    for (&expected, &actual) in registered.as_bytes().iter().zip(input.as_bytes()) {
        let byte_order = expected.cmp(&ascii_upper(actual));

        if byte_order != Ordering::Equal {
            return byte_order;
        }
    }

    Ordering::Equal
}

macro_rules! define_function_registry {
    (
        canonical { $($variant:ident => $canonical:literal, $value_args:expr;)+ }
    ) => {
        const FUNCTION_NAMES: &[(&str, Func)] = &[
            $(($canonical, Func::$variant),)+
        ];

        /// The function a name calls, in any letter case; `None` for a name
        /// that is not a function of this engine.
        #[inline(never)]
        pub(crate) fn lookup_func(name: &str) -> Option<Func> {
            if let Ok(index) = FUNCTION_NAMES
                .binary_search_by(|(registered, _)| registered_name_cmp(registered, name))
            {
                return Some(FUNCTION_NAMES[index].1);
            }

            #[cfg(feature = "analysis")]
            if let Some(id) = crate::eval::analysis::lookup(name) {
                // A parse is the first place a family is known to be needed,
                // so its module starts loading before the first evaluation.
                let _ = crate::eval::analysis::resident(id);
                return Some(Func::Analysis(id));
            }

            None
        }

        #[cfg_attr(
            not(feature = "analysis"),
            expect(
                clippy::missing_const_for_fn,
                reason = "with the analysis feature it reads the family table, which a const fn cannot"
            )
        )]
        pub(super) fn func_name(func: Func) -> &'static str {
            match func {
                $(Func::$variant => $canonical,)+
                Func::AnchorArray => "ANCHORARRAY",
                Func::Union => "UNION",
                Func::Intersect => "INTERSECT",
                Func::Single => "SINGLE",
                Func::RangeOp => "RANGE",
                Func::TrimRef(edges) => edges.excel_name(),
                #[cfg(feature = "analysis")]
                Func::Analysis(id) => crate::eval::analysis::name(id),
            }
        }

        /// The index of `func`'s argument shape in `signatures::PROFILES`,
        /// found from its name at compile time; 0 checks nothing.
        #[cfg_attr(
            not(feature = "analysis"),
            expect(
                clippy::missing_const_for_fn,
                reason = "with the analysis feature it reads the family table, which a const fn cannot"
            )
        )]
        pub(super) fn func_profile(func: Func) -> u8 {
            match func {
                $(Func::$variant => const { super::signatures::profile_of($canonical) },)+
                Func::AnchorArray
                | Func::Union
                | Func::Intersect
                | Func::Single
                | Func::RangeOp
                | Func::TrimRef(_) => 0,
                #[cfg(feature = "analysis")]
                Func::Analysis(id) => crate::eval::analysis::profile(id),
            }
        }

        /// The arguments of `func` that take one value, as the registry
        /// declares them; each analysis family declares its own functions.
        #[cfg_attr(
            not(feature = "analysis"),
            expect(
                clippy::missing_const_for_fn,
                reason = "with the analysis feature it reads the family table, which a const fn cannot"
            )
        )]
        pub(crate) fn value_args(func: Func) -> ValueArgs {
            match func {
                $(Func::$variant => const { $value_args },)+
                Func::AnchorArray
                | Func::Union
                | Func::Intersect
                | Func::Single
                | Func::RangeOp
                | Func::TrimRef(_) => ValueArgs::NONE,
                #[cfg(feature = "analysis")]
                Func::Analysis(id) => crate::eval::analysis::value_args(id),
            }
        }
    };
}

#[cfg(feature = "analysis")]
pub(crate) fn function_names() -> Vec<String> {
    use crate::convert::{u32_from_usize, usize_from_u32};

    let names: Vec<&str> = FUNCTION_NAMES
        .iter()
        .map(|(name, _)| *name)
        .chain(crate::eval::analysis::names())
        .collect();
    // The shared index sort: a sort of `String`s would compile its own copy.
    let mut order: Vec<u32> = (0..u32_from_usize(names.len())).collect();
    crate::sorting::sort_indices_by(&mut order, &mut |left, right| {
        names[usize_from_u32(left)].cmp(names[usize_from_u32(right)])
    });
    let mut sorted: Vec<String> = order
        .iter()
        .map(|&index| names[usize_from_u32(index)].to_owned())
        .collect();
    sorted.dedup();

    sorted
}

// Each built-in function: its variant, its name in formulas, and the arguments
// that take one value, where an array or a range runs the function once for
// each element (`eval/lift.rs`). `ValueArgs::NONE` says that every argument
// takes a range, an array or a reference as a whole, or that the function
// reads arrays by a rule of its own (IF, CHOOSE, LET, CHOOSEROWS). The names
// are sorted as `registered_name_cmp` orders them.
define_function_registry! {
    canonical {
        ToNumber => "N", ValueArgs::NONE;
        ToText => "T", ValueArgs::NONE;
        Fv => "FV", ValueArgs::ALL;
        If => "IF", ValueArgs::NONE;
        Ln => "LN", ValueArgs::ALL;
        Na => "NA", ValueArgs::NONE;
        Or => "OR", ValueArgs::NONE;
        Pi => "PI", ValueArgs::NONE;
        Pv => "PV", ValueArgs::ALL;
        Abs => "ABS", ValueArgs::ALL;
        And => "AND", ValueArgs::NONE;
        Cos => "COS", ValueArgs::ALL;
        Cot => "COT", ValueArgs::ALL;
        Csc => "CSC", ValueArgs::ALL;
        Day => "DAY", ValueArgs::ALL;
        Exp => "EXP", ValueArgs::ALL;
        Gcd => "GCD", ValueArgs::NONE;
        Ifs => "IFS", ValueArgs::NONE;
        Int => "INT", ValueArgs::ALL;
        Irr => "IRR", ValueArgs::at(&[1]);
        Lcm => "LCM", ValueArgs::NONE;
        Len => "LEN", ValueArgs::ALL;
        Let => "LET", ValueArgs::NONE;
        Log => "LOG", ValueArgs::ALL;
        Max => "MAX", ValueArgs::NONE;
        Mid => "MID", ValueArgs::ALL;
        Min => "MIN", ValueArgs::NONE;
        Mod => "MOD", ValueArgs::ALL;
        Not => "NOT", ValueArgs::ALL;
        Now => "NOW", ValueArgs::NONE;
        Npv => "NPV", ValueArgs::at(&[0]);
        Odd => "ODD", ValueArgs::ALL;
        Pmt => "PMT", ValueArgs::ALL;
        Row => "ROW", ValueArgs::NONE;
        Sec => "SEC", ValueArgs::ALL;
        Sin => "SIN", ValueArgs::ALL;
        Sum => "SUM", ValueArgs::NONE;
        Tan => "TAN", ValueArgs::ALL;
        Xor => "XOR", ValueArgs::NONE;
        Acos => "ACOS", ValueArgs::ALL;
        Acot => "ACOT", ValueArgs::ALL;
        Asin => "ASIN", ValueArgs::ALL;
        Atan => "ATAN", ValueArgs::ALL;
        Base => "BASE", ValueArgs::ALL;
        Cell => "CELL", ValueArgs::at(&[0]);
        Char => "CHAR", ValueArgs::ALL;
        Code => "CODE", ValueArgs::ALL;
        Cosh => "COSH", ValueArgs::ALL;
        Coth => "COTH", ValueArgs::ALL;
        Csch => "CSCH", ValueArgs::ALL;
        Date => "DATE", ValueArgs::ALL;
        Days => "DAYS", ValueArgs::ALL;
        Drop => "DROP", ValueArgs::NONE;
        Even => "EVEN", ValueArgs::ALL;
        Find => "FIND", ValueArgs::ALL;
        Hour => "HOUR", ValueArgs::ALL;
        IfNa => "IFNA", ValueArgs::NONE;
        Info => "INFO", ValueArgs::at(&[0]);
        Ipmt => "IPMT", ValueArgs::ALL;
        IsNa => "ISNA", ValueArgs::ALL;
        Left => "LEFT", ValueArgs::ALL;
        MaxA => "MAXA", ValueArgs::NONE;
        MinA => "MINA", ValueArgs::NONE;
        Ppmt => "PPMT", ValueArgs::ALL;
        Rand => "RAND", ValueArgs::NONE;
        Rate => "RATE", ValueArgs::ALL;
        Rept => "REPT", ValueArgs::ALL;
        Rows => "ROWS", ValueArgs::NONE;
        Sech => "SECH", ValueArgs::ALL;
        Sign => "SIGN", ValueArgs::ALL;
        Sinh => "SINH", ValueArgs::ALL;
        Sort => "SORT", ValueArgs::NONE;
        Sqrt => "SQRT", ValueArgs::ALL;
        Take => "TAKE", ValueArgs::NONE;
        Tanh => "TANH", ValueArgs::ALL;
        Text => "TEXT", ValueArgs::ALL;
        Time => "TIME", ValueArgs::ALL;
        Trim => "TRIM", ValueArgs::ALL;
        True => "TRUE", ValueArgs::NONE;
        Type => "TYPE", ValueArgs::NONE;
        VarA => "VARA", ValueArgs::NONE;
        Year => "YEAR", ValueArgs::ALL;
        Acosh => "ACOSH", ValueArgs::ALL;
        Acoth => "ACOTH", ValueArgs::ALL;
        Areas => "AREAS", ValueArgs::NONE;
        Asinh => "ASINH", ValueArgs::ALL;
        Atan2 => "ATAN2", ValueArgs::ALL;
        Atanh => "ATANH", ValueArgs::ALL;
        Clean => "CLEAN", ValueArgs::ALL;
        Count => "COUNT", ValueArgs::NONE;
        EDate => "EDATE", ValueArgs::ALL.refusing_ranges();
        Exact => "EXACT", ValueArgs::ALL;
        False => "FALSE", ValueArgs::NONE;
        Floor => "FLOOR", ValueArgs::ALL;
        Index => "INDEX", ValueArgs::NONE;
        IsErr => "ISERR", ValueArgs::ALL;
        IsOdd => "ISODD", ValueArgs::ALL.refusing_ranges();
        IsRef => "ISREF", ValueArgs::NONE;
        Large => "LARGE", ValueArgs::at(&[1]);
        Log10 => "LOG10", ValueArgs::ALL;
        Lower => "LOWER", ValueArgs::ALL;
        Match => "MATCH", ValueArgs::at(&[0, 2]);
        Month => "MONTH", ValueArgs::ALL;
        Power => "POWER", ValueArgs::ALL;
        Right => "RIGHT", ValueArgs::ALL;
        Roman => "ROMAN", ValueArgs::ALL;
        Round => "ROUND", ValueArgs::ALL;
        Sheet => "SHEET", ValueArgs::NONE;
        Small => "SMALL", ValueArgs::at(&[1]);
        SumIf => "SUMIF", ValueArgs::at(&[1]);
        Today => "TODAY", ValueArgs::NONE;
        Trunc => "TRUNC", ValueArgs::ALL;
        Upper => "UPPER", ValueArgs::ALL;
        Value => "VALUE", ValueArgs::ALL;
        VarP => "VAR.P", ValueArgs::NONE;
        VarS => "VAR.S", ValueArgs::NONE;
        VarPA => "VARPA", ValueArgs::NONE;
        Arabic => "ARABIC", ValueArgs::ALL;
        Choose => "CHOOSE", ValueArgs::NONE;
        Column => "COLUMN", ValueArgs::NONE;
        Concat => "CONCAT", ValueArgs::NONE;
        Correl => "CORREL", ValueArgs::NONE;
        CountA => "COUNTA", ValueArgs::NONE;
        Filter => "FILTER", ValueArgs::NONE;
        IsEven => "ISEVEN", ValueArgs::ALL.refusing_ranges();
        IsText => "ISTEXT", ValueArgs::ALL;
        Lookup => "LOOKUP", ValueArgs::at(&[0]);
        MaxIfs => "MAXIFS", ValueArgs::every_second_from(2);
        Median => "MEDIAN", ValueArgs::NONE;
        MinIfs => "MINIFS", ValueArgs::every_second_from(2);
        Minute => "MINUTE", ValueArgs::ALL;
        MRound => "MROUND", ValueArgs::ALL.refusing_ranges();
        Offset => "OFFSET", ValueArgs::NONE;
        Proper => "PROPER", ValueArgs::ALL;
        Search => "SEARCH", ValueArgs::ALL;
        Second => "SECOND", ValueArgs::ALL;
        Sheets => "SHEETS", ValueArgs::NONE;
        StdevA => "STDEVA", ValueArgs::NONE;
        SumIfs => "SUMIFS", ValueArgs::every_second_from(2);
        Switch => "SWITCH", ValueArgs::NONE;
        Unique => "UNIQUE", ValueArgs::NONE;
        XMatch => "XMATCH", ValueArgs::at(&[0, 2, 3]);
        Address => "ADDRESS", ValueArgs::ALL;
        Average => "AVERAGE", ValueArgs::NONE;
        Ceiling => "CEILING", ValueArgs::ALL;
        Columns => "COLUMNS", ValueArgs::NONE;
        CountIf => "COUNTIF", ValueArgs::at(&[1]);
        Days360 => "DAYS360", ValueArgs::ALL;
        Decimal => "DECIMAL", ValueArgs::ALL;
        Degrees => "DEGREES", ValueArgs::ALL;
        EOMonth => "EOMONTH", ValueArgs::ALL.refusing_ranges();
        GeoMean => "GEOMEAN", ValueArgs::NONE;
        HLookup => "HLOOKUP", ValueArgs::at(&[0, 2, 3]);
        IfError => "IFERROR", ValueArgs::NONE;
        IsBlank => "ISBLANK", ValueArgs::ALL;
        IsError => "ISERROR", ValueArgs::ALL;
        Product => "PRODUCT", ValueArgs::NONE;
        Radians => "RADIANS", ValueArgs::ALL;
        RankEq => "RANK.EQ", ValueArgs::at(&[0, 2]);
        Replace => "REPLACE", ValueArgs::ALL;
        RoundUp => "ROUNDUP", ValueArgs::ALL;
        StdevP => "STDEV.P", ValueArgs::NONE;
        StdevS => "STDEV.S", ValueArgs::NONE;
        StdevPA => "STDEVPA", ValueArgs::NONE;
        UniChar => "UNICHAR", ValueArgs::ALL;
        Unicode => "UNICODE", ValueArgs::ALL;
        VLookup => "VLOOKUP", ValueArgs::at(&[0, 2, 3]);
        Weekday => "WEEKDAY", ValueArgs::ALL;
        WeekNum => "WEEKNUM", ValueArgs::ALL.refusing_ranges();
        Workday => "WORKDAY", ValueArgs::at(&[0, 1]).refusing_ranges();
        XLookup => "XLOOKUP", ValueArgs::at(&[0, 4, 5]);
        AverageA => "AVERAGEA", ValueArgs::NONE;
        CountIfs => "COUNTIFS", ValueArgs::every_second_from(1);
        Indirect => "INDIRECT", ValueArgs::NONE;
        IsNumber => "ISNUMBER", ValueArgs::ALL;
        Quotient => "QUOTIENT", ValueArgs::ALL.refusing_ranges();
        Sequence => "SEQUENCE", ValueArgs::ALL;
        Subtotal => "SUBTOTAL", ValueArgs::at(&[0]);
        TextJoin => "TEXTJOIN", ValueArgs::at(&[1]);
        YearFrac => "YEARFRAC", ValueArgs::ALL.refusing_ranges();
        AverageIf => "AVERAGEIF", ValueArgs::at(&[1]);
        DateValue => "DATEVALUE", ValueArgs::ALL;
        Hyperlink => "HYPERLINK", ValueArgs::ALL;
        IsFormula => "ISFORMULA", ValueArgs::NONE;
        IsLogical => "ISLOGICAL", ValueArgs::ALL;
        IsNonText => "ISNONTEXT", ValueArgs::ALL;
        ModeSngl => "MODE.SNGL", ValueArgs::NONE;
        RoundDown => "ROUNDDOWN", ValueArgs::ALL;
        TimeValue => "TIMEVALUE", ValueArgs::ALL;
        Transpose => "TRANSPOSE", ValueArgs::NONE;
        TrimRange => "TRIMRANGE", ValueArgs::NONE;
        AverageIfs => "AVERAGEIFS", ValueArgs::every_second_from(2);
        ChooseCols => "CHOOSECOLS", ValueArgs::NONE;
        ChooseRows => "CHOOSEROWS", ValueArgs::NONE;
        CountBlank => "COUNTBLANK", ValueArgs::NONE;
        ErrorType => "ERROR.TYPE", ValueArgs::ALL;
        Substitute => "SUBSTITUTE", ValueArgs::ALL;
        SumProduct => "SUMPRODUCT", ValueArgs::NONE;
        Concatenate => "CONCATENATE", ValueArgs::ALL;
        FormulaText => "FORMULATEXT", ValueArgs::NONE;
        IsoCeiling => "ISO.CEILING", ValueArgs::ALL;
        NetworkDays => "NETWORKDAYS", ValueArgs::at(&[0, 1]).refusing_ranges();
        NumberValue => "NUMBERVALUE", ValueArgs::ALL;
        RandBetween => "RANDBETWEEN", ValueArgs::ALL.refusing_ranges();
        CovarianceP => "COVARIANCE.P", ValueArgs::NONE;
        CovarianceS => "COVARIANCE.S", ValueArgs::NONE;
        QuartileInc => "QUARTILE.INC", ValueArgs::at(&[1]);
        FloorPrecise => "FLOOR.PRECISE", ValueArgs::ALL;
        PercentileInc => "PERCENTILE.INC", ValueArgs::at(&[1]);
        CeilingPrecise => "CEILING.PRECISE", ValueArgs::ALL;
    }
}
