//! Built-in function names: the `Func` registry and name lookup.

use super::*;
use crate::eval::LiftedArgs;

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
        canonical { $($variant:ident => $canonical:literal, $lifted_args:expr;)+ }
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

            if let Some(id) = crate::eval::analysis::lookup(name) {
                // A parse is the first place a family is known to be needed,
                // so its module starts loading before the first evaluation.
                let _ = crate::eval::analysis::resident(id);
                return Some(Func::Analysis(id));
            }

            None
        }

        pub(super) fn func_name(func: Func) -> &'static str {
            match func {
                $(Func::$variant => $canonical,)+
                Func::AnchorArray => "ANCHORARRAY",
                Func::Union => "UNION",
                Func::Intersect => "INTERSECT",
                Func::Single => "SINGLE",
                Func::RangeOp => "RANGE",
                Func::TrimRef(edges) => edges.excel_name(),
                Func::Analysis(id) => crate::eval::analysis::name(id),
            }
        }

        /// The index of `func`'s argument shape in `signatures::PROFILES`,
        /// found from its name at compile time; 0 checks nothing.
        pub(super) fn func_profile(func: Func) -> u8 {
            match func {
                $(Func::$variant => const { super::signatures::profile_of($canonical) },)+
                Func::AnchorArray
                | Func::Union
                | Func::Intersect
                | Func::Single
                | Func::RangeOp
                | Func::TrimRef(_) => 0,
                Func::Analysis(id) => crate::eval::analysis::profile(id),
            }
        }

        pub(crate) fn lifted_args(func: Func) -> LiftedArgs {
            match func {
                $(Func::$variant => const { $lifted_args },)+
                Func::AnchorArray
                | Func::Union
                | Func::Intersect
                | Func::Single
                | Func::RangeOp
                | Func::TrimRef(_) => LiftedArgs::NONE,
                Func::Analysis(id) => crate::eval::analysis::lifted_args(id),
            }
        }
    };
}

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

// `LiftedArgs::NONE` also stands for functions with an array rule of their own
// (IF, CHOOSE, LET, CHOOSEROWS). Sorted by `registered_name_cmp`.
define_function_registry! {
    canonical {
        ToNumber => "N", LiftedArgs::ALL.reading_references();
        ToText => "T", LiftedArgs::ALL.reading_references();
        Fv => "FV", LiftedArgs::ALL;
        If => "IF", LiftedArgs::NONE;
        Ln => "LN", LiftedArgs::ALL;
        Na => "NA", LiftedArgs::NONE;
        Or => "OR", LiftedArgs::NONE;
        Pi => "PI", LiftedArgs::NONE;
        Pv => "PV", LiftedArgs::ALL;
        Abs => "ABS", LiftedArgs::ALL;
        And => "AND", LiftedArgs::NONE;
        Cos => "COS", LiftedArgs::ALL;
        Cot => "COT", LiftedArgs::ALL;
        Csc => "CSC", LiftedArgs::ALL;
        Day => "DAY", LiftedArgs::ALL;
        Exp => "EXP", LiftedArgs::ALL;
        Gcd => "GCD", LiftedArgs::NONE.of_tool_pak();
        Ifs => "IFS", LiftedArgs::NONE;
        Int => "INT", LiftedArgs::ALL;
        Irr => "IRR", LiftedArgs::at(&[1]);
        Lcm => "LCM", LiftedArgs::NONE.of_tool_pak();
        Len => "LEN", LiftedArgs::ALL;
        Let => "LET", LiftedArgs::NONE;
        Log => "LOG", LiftedArgs::ALL;
        Max => "MAX", LiftedArgs::NONE.reading_first_cells();
        Mid => "MID", LiftedArgs::ALL;
        Min => "MIN", LiftedArgs::NONE.reading_first_cells();
        Mod => "MOD", LiftedArgs::ALL;
        Not => "NOT", LiftedArgs::ALL;
        Now => "NOW", LiftedArgs::NONE;
        Npv => "NPV", LiftedArgs::at(&[0]).reading_first_cells();
        Odd => "ODD", LiftedArgs::ALL;
        Pmt => "PMT", LiftedArgs::ALL;
        Row => "ROW", LiftedArgs::NONE.references_elsewhere();
        Sec => "SEC", LiftedArgs::ALL;
        Sin => "SIN", LiftedArgs::ALL;
        Sum => "SUM", LiftedArgs::NONE.reading_first_cells();
        Tan => "TAN", LiftedArgs::ALL;
        Xor => "XOR", LiftedArgs::NONE;
        Acos => "ACOS", LiftedArgs::ALL;
        Acot => "ACOT", LiftedArgs::ALL;
        Asin => "ASIN", LiftedArgs::ALL;
        Atan => "ATAN", LiftedArgs::ALL;
        Base => "BASE", LiftedArgs::ALL;
        Cell => "CELL", LiftedArgs::at(&[0]).references_elsewhere();
        Char => "CHAR", LiftedArgs::ALL;
        Code => "CODE", LiftedArgs::ALL;
        Cosh => "COSH", LiftedArgs::ALL;
        Coth => "COTH", LiftedArgs::ALL;
        Csch => "CSCH", LiftedArgs::ALL;
        Date => "DATE", LiftedArgs::ALL;
        Days => "DAYS", LiftedArgs::ALL;
        Drop => "DROP", LiftedArgs::at(&[1, 2]);
        Even => "EVEN", LiftedArgs::ALL;
        Find => "FIND", LiftedArgs::ALL;
        Hour => "HOUR", LiftedArgs::ALL;
        IfNa => "IFNA", LiftedArgs::NONE;
        Info => "INFO", LiftedArgs::at(&[0]);
        Ipmt => "IPMT", LiftedArgs::ALL;
        IsNa => "ISNA", LiftedArgs::ALL;
        Left => "LEFT", LiftedArgs::ALL;
        MaxA => "MAXA", LiftedArgs::NONE.reading_first_cells();
        MinA => "MINA", LiftedArgs::NONE.reading_first_cells();
        Ppmt => "PPMT", LiftedArgs::ALL;
        Rand => "RAND", LiftedArgs::NONE;
        Rate => "RATE", LiftedArgs::ALL;
        Rept => "REPT", LiftedArgs::ALL;
        Rows => "ROWS", LiftedArgs::NONE;
        Sech => "SECH", LiftedArgs::ALL;
        Sign => "SIGN", LiftedArgs::ALL;
        Sinh => "SINH", LiftedArgs::ALL;
        Sort => "SORT", LiftedArgs::NONE;
        Sqrt => "SQRT", LiftedArgs::ALL;
        Take => "TAKE", LiftedArgs::at(&[1, 2]);
        Tanh => "TANH", LiftedArgs::ALL;
        Text => "TEXT", LiftedArgs::ALL;
        Time => "TIME", LiftedArgs::ALL;
        Trim => "TRIM", LiftedArgs::ALL;
        True => "TRUE", LiftedArgs::NONE;
        Type => "TYPE", LiftedArgs::NONE;
        VarA => "VARA", LiftedArgs::NONE.reading_first_cells();
        Year => "YEAR", LiftedArgs::ALL;
        Acosh => "ACOSH", LiftedArgs::ALL;
        Acoth => "ACOTH", LiftedArgs::ALL;
        Areas => "AREAS", LiftedArgs::NONE.references_elsewhere();
        Asinh => "ASINH", LiftedArgs::ALL;
        Atan2 => "ATAN2", LiftedArgs::ALL;
        Atanh => "ATANH", LiftedArgs::ALL;
        Clean => "CLEAN", LiftedArgs::ALL;
        Count => "COUNT", LiftedArgs::NONE;
        EDate => "EDATE", LiftedArgs::ALL.of_tool_pak();
        Exact => "EXACT", LiftedArgs::ALL;
        False => "FALSE", LiftedArgs::NONE;
        Floor => "FLOOR", LiftedArgs::ALL;
        Index => "INDEX", LiftedArgs::at(&[1, 2, 3]);
        IsErr => "ISERR", LiftedArgs::ALL;
        IsOdd => "ISODD", LiftedArgs::ALL.of_tool_pak();
        IsRef => "ISREF", LiftedArgs::NONE;
        Large => "LARGE", LiftedArgs::at(&[1]);
        Log10 => "LOG10", LiftedArgs::ALL;
        Lower => "LOWER", LiftedArgs::ALL;
        Match => "MATCH", LiftedArgs::at(&[0, 2]);
        Month => "MONTH", LiftedArgs::ALL;
        Power => "POWER", LiftedArgs::ALL;
        Right => "RIGHT", LiftedArgs::ALL;
        Roman => "ROMAN", LiftedArgs::ALL;
        Round => "ROUND", LiftedArgs::ALL;
        Sheet => "SHEET", LiftedArgs::NONE;
        Small => "SMALL", LiftedArgs::at(&[1]);
        SumIf => "SUMIF", LiftedArgs::at(&[1]).references_elsewhere();
        Today => "TODAY", LiftedArgs::NONE;
        Trunc => "TRUNC", LiftedArgs::ALL;
        Upper => "UPPER", LiftedArgs::ALL;
        Value => "VALUE", LiftedArgs::ALL;
        VarP => "VAR.P", LiftedArgs::NONE.reading_first_cells();
        VarS => "VAR.S", LiftedArgs::NONE.reading_first_cells();
        VarPA => "VARPA", LiftedArgs::NONE.reading_first_cells();
        Arabic => "ARABIC", LiftedArgs::ALL;
        Choose => "CHOOSE", LiftedArgs::NONE;
        Column => "COLUMN", LiftedArgs::NONE.references_elsewhere();
        Concat => "CONCAT", LiftedArgs::NONE;
        Correl => "CORREL", LiftedArgs::NONE;
        CountA => "COUNTA", LiftedArgs::NONE;
        Filter => "FILTER", LiftedArgs::NONE;
        IsEven => "ISEVEN", LiftedArgs::ALL.of_tool_pak();
        IsText => "ISTEXT", LiftedArgs::ALL;
        Lookup => "LOOKUP", LiftedArgs::at(&[0]);
        MaxIfs => "MAXIFS", LiftedArgs::every_second_from(2).references_elsewhere();
        Median => "MEDIAN", LiftedArgs::NONE;
        MinIfs => "MINIFS", LiftedArgs::every_second_from(2).references_elsewhere();
        Minute => "MINUTE", LiftedArgs::ALL;
        MRound => "MROUND", LiftedArgs::ALL.of_tool_pak();
        Offset => "OFFSET", LiftedArgs::at(&[1, 2, 3, 4]).references_elsewhere();
        Proper => "PROPER", LiftedArgs::ALL;
        Search => "SEARCH", LiftedArgs::ALL;
        Second => "SECOND", LiftedArgs::ALL;
        Sheets => "SHEETS", LiftedArgs::NONE;
        StdevA => "STDEVA", LiftedArgs::NONE.reading_first_cells();
        SumIfs => "SUMIFS", LiftedArgs::every_second_from(2).references_elsewhere();
        Switch => "SWITCH", LiftedArgs::NONE;
        Unique => "UNIQUE", LiftedArgs::NONE;
        XMatch => "XMATCH", LiftedArgs::at(&[0, 2, 3]);
        Address => "ADDRESS", LiftedArgs::ALL;
        Average => "AVERAGE", LiftedArgs::NONE.reading_first_cells();
        Ceiling => "CEILING", LiftedArgs::ALL;
        Columns => "COLUMNS", LiftedArgs::NONE;
        CountIf => "COUNTIF", LiftedArgs::at(&[1]).references_elsewhere();
        Days360 => "DAYS360", LiftedArgs::ALL;
        Decimal => "DECIMAL", LiftedArgs::ALL;
        Degrees => "DEGREES", LiftedArgs::ALL;
        EOMonth => "EOMONTH", LiftedArgs::ALL.of_tool_pak();
        GeoMean => "GEOMEAN", LiftedArgs::NONE.reading_first_cells();
        HLookup => "HLOOKUP", LiftedArgs::at(&[0, 2, 3]);
        IfError => "IFERROR", LiftedArgs::NONE;
        IsBlank => "ISBLANK", LiftedArgs::ALL;
        IsError => "ISERROR", LiftedArgs::ALL;
        Product => "PRODUCT", LiftedArgs::NONE.reading_first_cells();
        Radians => "RADIANS", LiftedArgs::ALL;
        RankEq => "RANK.EQ", LiftedArgs::at(&[0, 2]).references_elsewhere();
        Replace => "REPLACE", LiftedArgs::ALL;
        RoundUp => "ROUNDUP", LiftedArgs::ALL;
        StdevP => "STDEV.P", LiftedArgs::NONE.reading_first_cells();
        StdevS => "STDEV.S", LiftedArgs::NONE.reading_first_cells();
        StdevPA => "STDEVPA", LiftedArgs::NONE.reading_first_cells();
        UniChar => "UNICHAR", LiftedArgs::ALL;
        Unicode => "UNICODE", LiftedArgs::ALL;
        VLookup => "VLOOKUP", LiftedArgs::at(&[0, 2, 3]);
        Weekday => "WEEKDAY", LiftedArgs::ALL;
        WeekNum => "WEEKNUM", LiftedArgs::ALL.of_tool_pak();
        Workday => "WORKDAY", LiftedArgs::at(&[0, 1]).of_tool_pak();
        XLookup => "XLOOKUP", LiftedArgs::at(&[0, 4, 5]);
        AverageA => "AVERAGEA", LiftedArgs::NONE.reading_first_cells();
        CountIfs => "COUNTIFS", LiftedArgs::every_second_from(1).references_elsewhere();
        Indirect => "INDIRECT", LiftedArgs::at(&[0, 1]);
        IsNumber => "ISNUMBER", LiftedArgs::ALL;
        Quotient => "QUOTIENT", LiftedArgs::ALL.of_tool_pak();
        Sequence => "SEQUENCE", LiftedArgs::ALL;
        Subtotal => "SUBTOTAL", LiftedArgs::at(&[0]).references_elsewhere();
        TextJoin => "TEXTJOIN", LiftedArgs::at(&[1]);
        YearFrac => "YEARFRAC", LiftedArgs::ALL.of_tool_pak();
        AverageIf => "AVERAGEIF", LiftedArgs::at(&[1]).references_elsewhere();
        DateValue => "DATEVALUE", LiftedArgs::ALL;
        Hyperlink => "HYPERLINK", LiftedArgs::ALL;
        IsFormula => "ISFORMULA", LiftedArgs::NONE.references_elsewhere();
        IsLogical => "ISLOGICAL", LiftedArgs::ALL;
        IsNonText => "ISNONTEXT", LiftedArgs::ALL;
        ModeSngl => "MODE.SNGL", LiftedArgs::NONE;
        RoundDown => "ROUNDDOWN", LiftedArgs::ALL;
        TimeValue => "TIMEVALUE", LiftedArgs::ALL;
        Transpose => "TRANSPOSE", LiftedArgs::NONE;
        TrimRange => "TRIMRANGE", LiftedArgs::at(&[1, 2]);
        AverageIfs => "AVERAGEIFS", LiftedArgs::every_second_from(2).references_elsewhere();
        ChooseCols => "CHOOSECOLS", LiftedArgs::NONE;
        ChooseRows => "CHOOSEROWS", LiftedArgs::NONE;
        CountBlank => "COUNTBLANK", LiftedArgs::NONE.references_elsewhere();
        ErrorType => "ERROR.TYPE", LiftedArgs::ALL;
        Substitute => "SUBSTITUTE", LiftedArgs::ALL;
        SumProduct => "SUMPRODUCT", LiftedArgs::NONE;
        Concatenate => "CONCATENATE", LiftedArgs::ALL;
        FormulaText => "FORMULATEXT", LiftedArgs::NONE.references_elsewhere();
        IsoCeiling => "ISO.CEILING", LiftedArgs::ALL;
        NetworkDays => "NETWORKDAYS", LiftedArgs::at(&[0, 1]).of_tool_pak();
        NumberValue => "NUMBERVALUE", LiftedArgs::ALL;
        RandBetween => "RANDBETWEEN", LiftedArgs::ALL.of_tool_pak();
        CovarianceP => "COVARIANCE.P", LiftedArgs::NONE;
        CovarianceS => "COVARIANCE.S", LiftedArgs::NONE;
        QuartileInc => "QUARTILE.INC", LiftedArgs::at(&[1]);
        FloorPrecise => "FLOOR.PRECISE", LiftedArgs::ALL;
        PercentileInc => "PERCENTILE.INC", LiftedArgs::at(&[1]);
        CeilingPrecise => "CEILING.PRECISE", LiftedArgs::ALL;
    }
}
