//! One row per worksheet function.

use super::{Again, Areas, Argument, Arguments, Behaviour, Declaration, Gives, Repeated, Spelling};
use crate::loadable_module::Module;

const PLAIN: Behaviour = Behaviour {
    gives: Gives::OneValue,
    may_be_reference: false,
    cell_is_range: false,
    areas: Areas::One,
    again: Again::Never,
};
const ARRAY: Behaviour = Behaviour {
    gives: Gives::Array,
    ..PLAIN
};
const VOLATILE: Behaviour = Behaviour {
    again: Again::EveryTime,
    ..PLAIN
};
const RANGE_AT_RUN: Behaviour = Behaviour {
    gives: Gives::RangeAtRun,
    may_be_reference: true,
    ..PLAIN
};
const LIST: Behaviour = Behaviour {
    cell_is_range: true,
    ..PLAIN
};
const LIST_OF_AREAS: Behaviour = Behaviour {
    areas: Areas::Union,
    ..LIST
};
const LIST_OF_SHEETS: Behaviour = Behaviour {
    areas: Areas::UnionAndSheets,
    ..LIST
};

/// Makes [`Func`], the families' own enums and [`DECLARATIONS`] from rows of
///
/// `variant = name, spelling, [required], [optional], repeated, behaviour;`
///
/// `core` functions are evaluated by the evaluator itself, grouped by the
/// module of their code; each family by its file in `eval/analysis`.
macro_rules! functions {
    (
        core {
            $($core_module:expr => {
                $($core:ident = $core_name:literal, $core_spelling:ident,
                    [$($core_required:ident),*], [$($core_optional:ident),*],
                    $core_repeated:ident $([$($core_again:ident),+])?, $core_behaviour:expr;)+
            })+
        }
        families {
            $(#[$lints:meta] $family:ident in $module:expr => {
                $($function:ident = $name:literal, $spelling:ident,
                    [$($required:ident),*], [$($optional:ident),*],
                    $repeated:ident $([$($again:ident),+])?, $behaviour:expr;)+
            })+
        }
    ) => {
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "the families' variants spell the Excel names"
        )]
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub(crate) enum Func {
            $($($core,)+)+
            $($($function,)+)+
        }

        impl Func {
            pub(crate) const ALL: &'static [Self] = &[
                $($(Self::$core,)+)+
                $($(Self::$function,)+)+
            ];
        }

        const CORE: &[Func] = &[$($(Func::$core,)+)+];
        pub(super) const CORE_COUNT: usize = CORE.len();

        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub(crate) enum Family {
            $($family,)+
        }

        impl Family {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$family,)+];

            #[expect(clippy::as_conversions, reason = "a fieldless enum's discriminant needs `as`")]
            pub(crate) const fn index(self) -> usize {
                self as usize
            }

            pub(crate) const fn module(self) -> Module {
                match self {
                    $(Self::$family => $module,)+
                }
            }
        }

        pub(super) static FAMILY_OF: [Family; Func::ALL.len() - CORE_COUNT] = [
            $($(functions!(@family $family $function),)+)+
        ];

        /// Each family's functions as an enum of their own, so that its
        /// evaluator matches every one of them and no other.
        pub(crate) mod family {
            use super::Func;

            $(
                #[$lints]
                #[derive(Clone, Copy, Debug, Eq, PartialEq)]
                pub(crate) enum $family {
                    $($function,)+
                }

                impl $family {
                    const ALL: &'static [Self] = &[$(Self::$function,)+];

                    /// `function`, which is one of this family.
                    pub(crate) const fn of(function: Func) -> Self {
                        const FIRST: Func = [$(Func::$function,)+][0];
                        Self::ALL[function.index() - FIRST.index()]
                    }
                }
            )+
        }

        pub(super) static DECLARATIONS: [Declaration; Func::ALL.len()] = [
            $($(functions!(@row $core_module, $core_name, $core_spelling,
                [$($core_required),*], [$($core_optional),*],
                $core_repeated $([$($core_again),+])?, $core_behaviour),)+)+
            $($(functions!(@row Some($module), $name, $spelling,
                [$($required),*], [$($optional),*],
                $repeated $([$($again),+])?, $behaviour),)+)+
        ];
    };
    (@family $family:ident $function:ident) => {
        Family::$family
    };
    (@row $module:expr, $name:literal, $spelling:ident,
        [$($required:ident),*], [$($optional:ident),*],
        $repeated:ident $([$($again:ident),+])?, $behaviour:expr) => {
        Declaration {
            name: $name,
            spelling: Spelling::$spelling,
            arguments: Arguments {
                required: &[$(Argument::$required),*],
                optional: &[$(Argument::$optional),*],
                repeated: Repeated::$repeated $((&[$(Argument::$again),+]))?,
            },
            behaviour: $behaviour,
            module: $module,
        }
    };
}

functions! {
    core {
        None => {
            Abs = "ABS", Name, [Value], [], Never, PLAIN;
            Address = "ADDRESS", Name, [Value, Value], [Value, Value, Value], Never, PLAIN;
            And = "AND", Name, [Range], [], InPart [Range], LIST;
            Areas = "AREAS", Name, [Reference], [], Never, PLAIN;
            Average = "AVERAGE", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            AverageA = "AVERAGEA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            AverageIf = "AVERAGEIF", Name, [Reference, Value], [Reference], Never, PLAIN;
            AverageIfs = "AVERAGEIFS", Name,
                [Reference, Reference, Value], [], Complete [Reference, Value],
                PLAIN;
            Ceiling = "CEILING", Name, [Value, Value], [], Never, PLAIN;
            CeilingPrecise = "CEILING.PRECISE", Future, [Value], [Value], Never, PLAIN;
            Cell = "CELL", Name, [Value], [Reference], Never, PLAIN;
            Char = "CHAR", Name, [Value], [], Never, PLAIN;
            Clean = "CLEAN", Name, [Value], [], Never, PLAIN;
            Code = "CODE", Name, [Value], [], Never, PLAIN;
            Column = "COLUMN", Name, [], [Reference], Never, PLAIN;
            Columns = "COLUMNS", Name, [Range], [], Never, PLAIN;
            Concat = "CONCAT", Future, [Range], [], InPart [Range], PLAIN;
            Concatenate = "CONCATENATE", Name, [Value], [], InPart [Value], PLAIN;
            Correl = "CORREL", Name, [Array, Array], [], Never, PLAIN;
            Count = "COUNT", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            CountA = "COUNTA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            CountBlank = "COUNTBLANK", Name, [Reference], [], Never, LIST;
            CountIf = "COUNTIF", Name, [Reference, Value], [], Never, PLAIN;
            CountIfs = "COUNTIFS", Name, [Reference, Value], [], Complete [Reference, Value], PLAIN;
            CovarianceP = "COVARIANCE.P", Future, [Array, Array], [], Never, PLAIN;
            CovarianceS = "COVARIANCE.S", Future, [Array, Array], [], Never, PLAIN;
            Date = "DATE", Name, [Value, Value, Value], [], Never, PLAIN;
            DateValue = "DATEVALUE", Name, [Value], [], Never, PLAIN;
            Day = "DAY", Name, [Value], [], Never, PLAIN;
            Days = "DAYS", Future, [Value, Value], [], Never, PLAIN;
            Days360 = "DAYS360", Name, [Value, Value], [Value], Never, PLAIN;
            Drop = "DROP", Future, [Range, FirstUnmarked], [FirstUnmarked], Never,
                Behaviour { may_be_reference: true, ..ARRAY };
            EDate = "EDATE", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            EOMonth = "EOMONTH", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            ErrorType = "ERROR.TYPE", Name, [Value], [], Never, PLAIN;
            Even = "EVEN", Name, [Value], [], Never, PLAIN;
            Exact = "EXACT", Name, [Value, Value], [], Never, PLAIN;
            Exp = "EXP", Name, [Value], [], Never, PLAIN;
            False = "FALSE", Name, [], [], Never, PLAIN;
            Filter = "FILTER", FutureWorksheet, [Range, Range], [FirstUnmarked], Never, ARRAY;
            Find = "FIND", Name, [Value, Value], [Value], Never, PLAIN;
            Floor = "FLOOR", Name, [Value, Value], [], Never, PLAIN;
            FloorPrecise = "FLOOR.PRECISE", Future, [Value], [Value], Never, PLAIN;
            FormulaText = "FORMULATEXT", Future, [Reference], [], Never,
                Behaviour { gives: Gives::OneForEachCell, ..PLAIN };
            Fv = "FV", Name, [Value, Value, Value], [Value, Value], Never, PLAIN;
            Gcd = "GCD", Name, [Range], [], InPart [Range], PLAIN;
            GeoMean = "GEOMEAN", Name, [Range], [], InPart [Range], LIST_OF_AREAS;
            HLookup = "HLOOKUP", Name, [Value, Range, Value], [Value], Never, PLAIN;
            Hour = "HOUR", Name, [Value], [], Never, PLAIN;
            Hyperlink = "HYPERLINK", Name, [Value], [Value], Never, PLAIN;
            Index = "INDEX", Name, [Array, First], [First, First], Never,
                Behaviour { gives: Gives::Selection, may_be_reference: true, ..PLAIN };
            Indirect = "INDIRECT", Name, [First], [First], Never,
                Behaviour { again: Again::EveryTime, ..RANGE_AT_RUN };
            Info = "INFO", Name, [Value], [], Never, VOLATILE;
            Int = "INT", Name, [Value], [], Never, PLAIN;
            Ipmt = "IPMT", Name, [Value, Value, Value, Value], [Value, Value], Never, PLAIN;
            Irr = "IRR", Name, [Array], [Value], Never, LIST;
            IsBlank = "ISBLANK", Name, [Value], [], Never, PLAIN;
            IsErr = "ISERR", Name, [Value], [], Never, PLAIN;
            IsError = "ISERROR", Name, [Value], [], Never, PLAIN;
            IsEven = "ISEVEN", Name, [ToolPak], [], Never, PLAIN;
            IsFormula = "ISFORMULA", Future, [Reference], [], Never,
                Behaviour { gives: Gives::OneForEachCell, ..PLAIN };
            IsLogical = "ISLOGICAL", Name, [Value], [], Never, PLAIN;
            IsNa = "ISNA", Name, [Value], [], Never, PLAIN;
            IsNonText = "ISNONTEXT", Name, [Value], [], Never, PLAIN;
            IsNumber = "ISNUMBER", Name, [Value], [], Never, PLAIN;
            IsoCeiling = "ISO.CEILING", Name, [Value], [Value], Never, PLAIN;
            IsOdd = "ISODD", Name, [ToolPak], [], Never, PLAIN;
            IsRef = "ISREF", Name, [Range], [], Never, PLAIN;
            IsText = "ISTEXT", Name, [Value], [], Never, PLAIN;
            Large = "LARGE", Name, [Range, Value], [], Never, LIST_OF_AREAS;
            Lcm = "LCM", Name, [Range], [], InPart [Range], PLAIN;
            Left = "LEFT", Name, [Value], [Value], Never, PLAIN;
            Len = "LEN", Name, [Value], [], Never, PLAIN;
            Let = "LET", Future, [Range, Range, Range], [], Complete [Range, Range],
                Behaviour { gives: Gives::WhatArgumentsGive, may_be_reference: true, ..PLAIN };
            Ln = "LN", Name, [Value], [], Never, PLAIN;
            Log = "LOG", Name, [Value], [Value], Never, PLAIN;
            Log10 = "LOG10", Name, [Value], [], Never, PLAIN;
            Lookup = "LOOKUP", Name, [Value, Array], [Array], Never, PLAIN;
            Lower = "LOWER", Name, [Value], [], Never, PLAIN;
            Match = "MATCH", Name, [Value, Range], [Value], Never, PLAIN;
            Max = "MAX", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            MaxA = "MAXA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            MaxIfs = "MAXIFS", Future,
                [Reference, Reference, Value], [], Complete [Reference, Value],
                PLAIN;
            Median = "MEDIAN", Name, [Range], [], InPart [Range], LIST_OF_AREAS;
            Mid = "MID", Name, [Value, Value, Value], [], Never, PLAIN;
            Min = "MIN", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            MinA = "MINA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            MinIfs = "MINIFS", Future,
                [Reference, Reference, Value], [], Complete [Reference, Value],
                PLAIN;
            Minute = "MINUTE", Name, [Value], [], Never, PLAIN;
            Mod = "MOD", Name, [Value, Value], [], Never, PLAIN;
            ModeSngl = "MODE.SNGL", Future, [Array], [], InPart [Array], LIST_OF_AREAS;
            Month = "MONTH", Name, [Value], [], Never, PLAIN;
            MRound = "MROUND", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            ToNumber = "N", Name, [FirstUnmarked], [], Never, PLAIN;
            Na = "NA", Name, [], [], Never, PLAIN;
            NetworkDays = "NETWORKDAYS", Name, [ToolPak, ToolPak], [Range], Never, PLAIN;
            Not = "NOT", Name, [Value], [], Never, PLAIN;
            Now = "NOW", Name, [], [], Never, VOLATILE;
            Npv = "NPV", Name, [Value, Range], [], InPart [Range], LIST;
            NumberValue = "NUMBERVALUE", Future, [Value], [Value, Value], Never, PLAIN;
            Odd = "ODD", Name, [Value], [], Never, PLAIN;
            Offset = "OFFSET", Name, [Reference, First, First], [First, First], Never,
                Behaviour { again: Again::EveryTime, ..RANGE_AT_RUN };
            Or = "OR", Name, [Range], [], InPart [Range], LIST;
            PercentileInc = "PERCENTILE.INC", Future, [Range, Value], [], Never, LIST_OF_AREAS;
            Pi = "PI", Name, [], [], Never, PLAIN;
            Pmt = "PMT", Name, [Value, Value, Value], [Value, Value], Never, PLAIN;
            Power = "POWER", Name, [Value, Value], [], Never, PLAIN;
            Ppmt = "PPMT", Name, [Value, Value, Value, Value], [Value, Value], Never, PLAIN;
            Product = "PRODUCT", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            Proper = "PROPER", Name, [Value], [], Never, PLAIN;
            Pv = "PV", Name, [Value, Value, Value], [Value, Value], Never, PLAIN;
            QuartileInc = "QUARTILE.INC", Future, [Range, Value], [], Never, LIST_OF_AREAS;
            Quotient = "QUOTIENT", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            Rand = "RAND", Name, [], [], Never,
                Behaviour { again: Again::EveryTimeAtRandom, ..PLAIN };
            RandBetween = "RANDBETWEEN", Name, [ToolPak, ToolPak], [], Never,
                Behaviour { again: Again::EveryTimeAtRandom, ..PLAIN };
            RankEq = "RANK.EQ", Future, [Value, Reference], [Value], Never,
                Behaviour { areas: Areas::Union, ..PLAIN };
            Rate = "RATE", Name, [Value, Value, Value], [Value, Value, Value], Never, PLAIN;
            Replace = "REPLACE", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            Rept = "REPT", Name, [Value, Value], [], Never, PLAIN;
            Right = "RIGHT", Name, [Value], [Value], Never, PLAIN;
            Round = "ROUND", Name, [Value, Value], [], Never, PLAIN;
            RoundDown = "ROUNDDOWN", Name, [Value, Value], [], Never, PLAIN;
            RoundUp = "ROUNDUP", Name, [Value, Value], [], Never, PLAIN;
            Row = "ROW", Name, [], [Reference], Never, PLAIN;
            Rows = "ROWS", Name, [Range], [], Never, PLAIN;
            Search = "SEARCH", Name, [Value, Value], [Value], Never, PLAIN;
            Second = "SECOND", Name, [Value], [], Never, PLAIN;
            Sequence = "SEQUENCE", Future, [Value], [Value, Value, Value], Never, ARRAY;
            Sheet = "SHEET", Future, [], [FirstUnmarked], Never, VOLATILE;
            Sheets = "SHEETS", Future, [], [Range], Never, VOLATILE;
            Sign = "SIGN", Name, [Value], [], Never, PLAIN;
            Small = "SMALL", Name, [Range, Value], [], Never, LIST_OF_AREAS;
            Sort = "SORT", FutureWorksheet,
                [Range], [FirstUnmarked, FirstUnmarked, FirstUnmarked], Never,
                ARRAY;
            Sqrt = "SQRT", Name, [Value], [], Never, PLAIN;
            StdevP = "STDEV.P", Future, [Range], [], InPart [Range], LIST_OF_SHEETS;
            StdevS = "STDEV.S", Future, [Range], [], InPart [Range], LIST_OF_SHEETS;
            StdevA = "STDEVA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            StdevPA = "STDEVPA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            Substitute = "SUBSTITUTE", Name, [Value, Value, Value], [Value], Never, PLAIN;
            Subtotal = "SUBTOTAL", Name, [Value, Reference], [], InPart [Reference], PLAIN;
            Sum = "SUM", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            SumIf = "SUMIF", Name, [Reference, Value], [Reference], Never, PLAIN;
            SumIfs = "SUMIFS", Name, [Reference, Reference, Value], [], Complete [Reference, Value],
                PLAIN;
            SumProduct = "SUMPRODUCT", Name, [Array], [], InPart [Array], LIST;
            ToText = "T", Name, [FirstUnmarked], [], Never, PLAIN;
            Take = "TAKE", Future, [Range, FirstUnmarked], [FirstUnmarked], Never,
                Behaviour { may_be_reference: true, ..ARRAY };
            Text = "TEXT", Name, [Value, Value], [], Never, PLAIN;
            TextJoin = "TEXTJOIN", Future, [FirstUnmarked, Value, Range], [], InPart [Range], PLAIN;
            Time = "TIME", Name, [Value, Value, Value], [], Never, PLAIN;
            TimeValue = "TIMEVALUE", Name, [Value], [], Never, PLAIN;
            Today = "TODAY", Name, [], [], Never, VOLATILE;
            Trim = "TRIM", Name, [Value], [], Never, PLAIN;
            True = "TRUE", Name, [], [], Never, PLAIN;
            Trunc = "TRUNC", Name, [Value], [Value], Never, PLAIN;
            Type = "TYPE", Name, [Range], [], Never, PLAIN;
            UniChar = "UNICHAR", Future, [Value], [], Never, PLAIN;
            Unicode = "UNICODE", Future, [Value], [], Never, PLAIN;
            Unique = "UNIQUE", Future, [Range], [FirstUnmarked, FirstUnmarked], Never, ARRAY;
            Upper = "UPPER", Name, [Value], [], Never, PLAIN;
            Value = "VALUE", Name, [Value], [], Never, PLAIN;
            VarP = "VAR.P", Future, [Range], [], InPart [Range], LIST_OF_SHEETS;
            VarS = "VAR.S", Future, [Range], [], InPart [Range], LIST_OF_SHEETS;
            VarA = "VARA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            VarPA = "VARPA", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            VLookup = "VLOOKUP", Name, [Value, Range, Value], [Value], Never, PLAIN;
            Weekday = "WEEKDAY", Name, [Value], [Value], Never, PLAIN;
            WeekNum = "WEEKNUM", Name, [ToolPak], [ToolPak], Never, PLAIN;
            Workday = "WORKDAY", Name, [ToolPak, ToolPak], [Range], Never, PLAIN;
            XLookup = "XLOOKUP", Future,
                [Value, Range, Range], [FirstUnmarked, Value, Value], Never,
                Behaviour { may_be_reference: true, ..PLAIN };
            XMatch = "XMATCH", Future, [Value, Range], [Value, Value], Never, PLAIN;
            Xor = "XOR", Future, [Range], [], InPart [Range], LIST;
            Year = "YEAR", Name, [Value], [], Never, PLAIN;
            YearFrac = "YEARFRAC", Name, [ToolPak, ToolPak], [ToolPak], Never, PLAIN;
        }
        Some(Module::Array) => {
            Choose = "CHOOSE", Name, [Selector, Branch], [], InPart [Branch],
                Behaviour { gives: Gives::WhatArgumentsGive, may_be_reference: true, ..PLAIN };
            ChooseCols = "CHOOSECOLS", Future, [Range, FirstUnmarked], [], InPart [FirstUnmarked],
                ARRAY;
            ChooseRows = "CHOOSEROWS", Future, [Range, FirstUnmarked], [], InPart [FirstUnmarked],
                ARRAY;
            If = "IF", Name, [Selector, Branch], [Branch], Never,
                Behaviour { gives: Gives::WhatArgumentsGive, may_be_reference: true, ..PLAIN };
            IfError = "IFERROR", Name, [Branch, Branch], [], Never,
                Behaviour { gives: Gives::WhatArgumentsGive, ..PLAIN };
            IfNa = "IFNA", Future, [Branch, Branch], [], Never,
                Behaviour { gives: Gives::WhatArgumentsGive, ..PLAIN };
            Ifs = "IFS", Future, [Selector, Branch], [], Complete [Selector, Branch],
                Behaviour { gives: Gives::WhatArgumentsGive, may_be_reference: true, ..PLAIN };
            Switch = "SWITCH", Future, [Selector, Branch, Branch], [], InPart [Branch, Branch],
                Behaviour { gives: Gives::WhatArgumentsGive, may_be_reference: true, ..PLAIN };
            Transpose = "TRANSPOSE", Name, [MarkedRange], [], Never, ARRAY;
            TrimRange = "TRIMRANGE", Future, [Range], [FirstUnmarked, FirstUnmarked], Never,
                Behaviour { may_be_reference: true, ..ARRAY };
        }
        Some(Module::Math) => {
            Acos = "ACOS", Name, [Value], [], Never, PLAIN;
            Acosh = "ACOSH", Name, [Value], [], Never, PLAIN;
            Acot = "ACOT", Future, [Value], [], Never, PLAIN;
            Acoth = "ACOTH", Future, [Value], [], Never, PLAIN;
            Arabic = "ARABIC", Future, [Value], [], Never, PLAIN;
            Asin = "ASIN", Name, [Value], [], Never, PLAIN;
            Asinh = "ASINH", Name, [Value], [], Never, PLAIN;
            Atan = "ATAN", Name, [Value], [], Never, PLAIN;
            Atan2 = "ATAN2", Name, [Value, Value], [], Never, PLAIN;
            Atanh = "ATANH", Name, [Value], [], Never, PLAIN;
            Base = "BASE", Future, [Value, Value], [Value], Never, PLAIN;
            Cos = "COS", Name, [Value], [], Never, PLAIN;
            Cosh = "COSH", Name, [Value], [], Never, PLAIN;
            Cot = "COT", Future, [Value], [], Never, PLAIN;
            Coth = "COTH", Future, [Value], [], Never, PLAIN;
            Csc = "CSC", Future, [Value], [], Never, PLAIN;
            Csch = "CSCH", Future, [Value], [], Never, PLAIN;
            Decimal = "DECIMAL", Future, [Value, Value], [], Never, PLAIN;
            Degrees = "DEGREES", Name, [Value], [], Never, PLAIN;
            Radians = "RADIANS", Name, [Value], [], Never, PLAIN;
            Roman = "ROMAN", Name, [Value], [Value], Never, PLAIN;
            Sec = "SEC", Future, [Value], [], Never, PLAIN;
            Sech = "SECH", Future, [Value], [], Never, PLAIN;
            Sin = "SIN", Name, [Value], [], Never, PLAIN;
            Sinh = "SINH", Name, [Value], [], Never, PLAIN;
            Tan = "TAN", Name, [Value], [], Never, PLAIN;
            Tanh = "TANH", Name, [Value], [], Never, PLAIN;
        }
        None => {
            // Only an operator or an XLSX file calls these; typing a name here calls nothing.
            AnchorArray = "ANCHORARRAY", Operator, [Range], [], Never,
                RANGE_AT_RUN;
            Intersect = "INTERSECT", Operator, [Range, Range], [], InPart [Range],
                Behaviour { may_be_reference: true, ..ARRAY };
            RangeOp = "RANGE", Operator, [Range, Range], [], InPart [Range], RANGE_AT_RUN;
            Single = "SINGLE", Operator, [Range], [], Never,
                Behaviour { may_be_reference: true, ..PLAIN };
            TrimBoth = "_TRO_ALL", Operator, [Range], [], Never, RANGE_AT_RUN;
            TrimLeading = "_TRO_LEADING", Operator, [Range], [], Never, RANGE_AT_RUN;
            TrimTrailing = "_TRO_TRAILING", Operator, [Range], [], Never, RANGE_AT_RUN;
            Union = "UNION", Operator, [Range], [], InPart [Range],
                Behaviour { may_be_reference: true, ..PLAIN };
        }
    }
    families {
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Groupby in Module::Array => {
            GROUPBY = "GROUPBY", Future,
                [Range, Range, Range], [Value, Value, Range, Range, Value], Never,
                ARRAY;
            PERCENTOF = "PERCENTOF", Future, [Range, Range], [], Never, PLAIN;
            PIVOTBY = "PIVOTBY", Future,
                [Range, Range, Range, Range],
                [Value, Value, Range, Value, Range, Range, FirstUnmarked], Never,
                ARRAY;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Aggregate in Module::Math => {
            AGGREGATE = "AGGREGATE", Future,
                [Value, FirstUnmarked, Array], [Array], InPart [ReferenceArray],
                PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Database in Module::Database => {
            DAVERAGE = "DAVERAGE", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DCOUNT = "DCOUNT", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DCOUNTA = "DCOUNTA", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DGET = "DGET", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DMAX = "DMAX", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DMIN = "DMIN", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DPRODUCT = "DPRODUCT", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DSTDEV = "DSTDEV", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DSTDEVP = "DSTDEVP", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DSUM = "DSUM", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DVAR = "DVAR", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
            DVARP = "DVARP", Name, [Reference, ToolPak, Range], [], Never, PLAIN;
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Dates in Module::Dates => {
            DATEDIF = "DATEDIF", Name, [Value, Value, Value], [], Never, PLAIN;
            ISOWEEKNUM = "ISOWEEKNUM", Future, [Value], [], Never, PLAIN;
            NETWORKDAYS_INTL = "NETWORKDAYS.INTL", Name,
                [ToolPak, ToolPak], [ToolPak, Range], Never,
                PLAIN;
            WORKDAY_INTL = "WORKDAY.INTL", Name, [ToolPak, ToolPak], [ToolPak, Range], Never, PLAIN;
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Descriptive in Module::Stats => {
            AVEDEV = "AVEDEV", Name, [Range], [], InPart [Range], LIST;
            DEVSQ = "DEVSQ", Name, [Range], [], InPart [Range], LIST;
            FORECAST = "FORECAST", Name, [Value, Array, Array], [], Never, PLAIN;
            FORECAST_LINEAR = "FORECAST.LINEAR", Future, [Value, Array, Array], [], Never, PLAIN;
            HARMEAN = "HARMEAN", Name, [Range], [], InPart [Range], LIST;
            INTERCEPT = "INTERCEPT", Name, [Array, Array], [], Never, PLAIN;
            KURT = "KURT", Name, [Range], [], InPart [Range], LIST;
            PEARSON = "PEARSON", Name, [Array, Array], [], Never, PLAIN;
            PERCENTILE_EXC = "PERCENTILE.EXC", Future, [Range, Value], [], Never, LIST;
            PERCENTRANK_EXC = "PERCENTRANK.EXC", Future, [Range, Value], [Value], Never, LIST;
            PERCENTRANK_INC = "PERCENTRANK.INC", Future, [Range, Value], [Value], Never, LIST;
            QUARTILE_EXC = "QUARTILE.EXC", Future, [Range, Value], [], Never, LIST;
            RANK_AVG = "RANK.AVG", Future, [Value, Reference], [Value], Never, PLAIN;
            RSQ = "RSQ", Name, [Array, Array], [], Never, PLAIN;
            SKEW = "SKEW", Name, [Range], [], InPart [Range], LIST;
            SKEW_P = "SKEW.P", Future, [Range], [], InPart [Range], LIST;
            SLOPE = "SLOPE", Name, [Array, Array], [], Never, PLAIN;
            STEYX = "STEYX", Name, [Array, Array], [], Never, PLAIN;
            TRIMMEAN = "TRIMMEAN", Name, [Range, Value], [], Never, LIST;
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Distributions in Module::Stats => {
            BETA_DIST = "BETA.DIST", Future, [Value, Value, Value, Value], [Value, Value], Never,
                PLAIN;
            BETA_INV = "BETA.INV", Future, [Value, Value, Value], [Value, Value], Never, PLAIN;
            BINOM_DIST = "BINOM.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
            CHISQ_DIST = "CHISQ.DIST", Future, [Value, Value, Value], [], Never, PLAIN;
            CHISQ_DIST_RT = "CHISQ.DIST.RT", Future, [Value, Value], [], Never, PLAIN;
            CHISQ_INV = "CHISQ.INV", Future, [Value, Value], [], Never, PLAIN;
            CHISQ_INV_RT = "CHISQ.INV.RT", Future, [Value, Value], [], Never, PLAIN;
            CONFIDENCE_NORM = "CONFIDENCE.NORM", Future, [Value, Value, Value], [], Never, PLAIN;
            CONFIDENCE_T = "CONFIDENCE.T", Future, [Value, Value, Value], [], Never, PLAIN;
            EXPON_DIST = "EXPON.DIST", Future, [Value, Value, Value], [], Never, PLAIN;
            F_DIST = "F.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
            F_DIST_RT = "F.DIST.RT", Future, [Value, Value, Value], [], Never, PLAIN;
            F_INV = "F.INV", Future, [Value, Value, Value], [], Never, PLAIN;
            F_INV_RT = "F.INV.RT", Future, [Value, Value, Value], [], Never, PLAIN;
            FISHER = "FISHER", Name, [Value], [], Never, PLAIN;
            FISHERINV = "FISHERINV", Name, [Value], [], Never, PLAIN;
            GAMMA = "GAMMA", Future, [Value], [], Never, PLAIN;
            GAMMA_DIST = "GAMMA.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
            GAMMA_INV = "GAMMA.INV", Future, [Value, Value, Value], [], Never, PLAIN;
            GAMMALN = "GAMMALN", Name, [Value], [], Never, PLAIN;
            GAMMALN_PRECISE = "GAMMALN.PRECISE", Future, [Value], [], Never, PLAIN;
            GAUSS = "GAUSS", Future, [Value], [], Never, PLAIN;
            LOGNORM_DIST = "LOGNORM.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
            LOGNORM_INV = "LOGNORM.INV", Future, [Value, Value, Value], [], Never, PLAIN;
            NORM_DIST = "NORM.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
            NORM_INV = "NORM.INV", Future, [Value, Value, Value], [], Never, PLAIN;
            NORM_S_DIST = "NORM.S.DIST", Future, [Value, Value], [], Never, PLAIN;
            NORM_S_INV = "NORM.S.INV", Future, [Value], [], Never, PLAIN;
            PHI = "PHI", Future, [Value], [], Never, PLAIN;
            POISSON_DIST = "POISSON.DIST", Future, [Value, Value, Value], [], Never, PLAIN;
            STANDARDIZE = "STANDARDIZE", Name, [Value, Value, Value], [], Never, PLAIN;
            T_DIST = "T.DIST", Future, [Value, Value, Value], [], Never, PLAIN;
            T_DIST_2T = "T.DIST.2T", Future, [Value, Value], [], Never, PLAIN;
            T_DIST_RT = "T.DIST.RT", Future, [Value, Value], [], Never, PLAIN;
            T_INV = "T.INV", Future, [Value, Value], [], Never, PLAIN;
            T_INV_2T = "T.INV.2T", Future, [Value, Value], [], Never, PLAIN;
            WEIBULL_DIST = "WEIBULL.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Compatibility in Module::Stats => {
            BETADIST = "BETADIST", Name, [Value, Value, Value], [Value, Value], Never, PLAIN;
            BETAINV = "BETAINV", Name, [Value, Value, Value], [Value, Value], Never, PLAIN;
            BINOMDIST = "BINOMDIST", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            CHIDIST = "CHIDIST", Name, [Value, Value], [], Never, PLAIN;
            CHIINV = "CHIINV", Name, [Value, Value], [], Never, PLAIN;
            CONFIDENCE = "CONFIDENCE", Name, [Value, Value, Value], [], Never, PLAIN;
            COVAR = "COVAR", Name, [Array, Array], [], Never, PLAIN;
            CRITBINOM = "CRITBINOM", Name, [Value, Value, Value], [], Never, PLAIN;
            EXPONDIST = "EXPONDIST", Name, [Value, Value, Value], [], Never, PLAIN;
            FDIST = "FDIST", Name, [Value, Value, Value], [], Never, PLAIN;
            FINV = "FINV", Name, [Value, Value, Value], [], Never, PLAIN;
            GAMMADIST = "GAMMADIST", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            GAMMAINV = "GAMMAINV", Name, [Value, Value, Value], [], Never, PLAIN;
            HYPGEOMDIST = "HYPGEOMDIST", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            LOGINV = "LOGINV", Name, [Value, Value, Value], [], Never, PLAIN;
            LOGNORMDIST = "LOGNORMDIST", Name, [Value, Value, Value], [], Never, PLAIN;
            MODE = "MODE", Name, [Array], [], InPart [Array], LIST_OF_AREAS;
            NEGBINOMDIST = "NEGBINOMDIST", Name, [Value, Value, Value], [], Never, PLAIN;
            NORMDIST = "NORMDIST", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            NORMINV = "NORMINV", Name, [Value, Value, Value], [], Never, PLAIN;
            NORMSDIST = "NORMSDIST", Name, [Value], [], Never, PLAIN;
            NORMSINV = "NORMSINV", Name, [Value], [], Never, PLAIN;
            POISSON = "POISSON", Name, [Value, Value, Value], [], Never, PLAIN;
            STDEV = "STDEV", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            STDEVP = "STDEVP", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            TDIST = "TDIST", Name, [Value, Value, Value], [], Never, PLAIN;
            TINV = "TINV", Name, [Value, Value], [], Never, PLAIN;
            VAR = "VAR", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            VARP = "VARP", Name, [Range], [], InPart [Range], LIST_OF_SHEETS;
            WEIBULL = "WEIBULL", Name, [Value, Value, Value, Value], [], Never, PLAIN;
        }
        #[expect(non_camel_case_types, reason = "variants spell the Excel names")]
        Discrete in Module::Stats => {
            BINOM_DIST_RANGE = "BINOM.DIST.RANGE", Future, [Value, Value, Value], [Value], Never,
                PLAIN;
            BINOM_INV = "BINOM.INV", Future, [Value, Value, Value], [], Never, PLAIN;
            HYPGEOM_DIST = "HYPGEOM.DIST", Future, [Value, Value, Value, Value, Value], [], Never,
                PLAIN;
            NEGBINOM_DIST = "NEGBINOM.DIST", Future, [Value, Value, Value, Value], [], Never, PLAIN;
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Hypothesis in Module::Stats => {
            CHISQ_TEST = "CHISQ.TEST", Future, [Array, Array], [], Never, PLAIN;
            CHITEST = "CHITEST", Name, [Array, Array], [], Never, PLAIN;
            F_TEST = "F.TEST", Future, [Array, Array], [], Never, PLAIN;
            FTEST = "FTEST", Name, [Array, Array], [], Never, PLAIN;
            T_TEST = "T.TEST", Future, [Array, Array, Value, Value], [], Never, PLAIN;
            TTEST = "TTEST", Name, [Array, Array, Value, Value], [], Never, PLAIN;
            Z_TEST = "Z.TEST", Future, [Range, Value], [Value], Never, PLAIN;
            ZTEST = "ZTEST", Name, [Range, Value], [Value], Never, PLAIN;
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Engineering in Module::Engineering => {
            BIN2DEC = "BIN2DEC", Name, [ToolPak], [], Never, PLAIN;
            BIN2HEX = "BIN2HEX", Name, [ToolPak], [ToolPak], Never, PLAIN;
            BIN2OCT = "BIN2OCT", Name, [ToolPak], [ToolPak], Never, PLAIN;
            BITAND = "BITAND", Future, [Value, Value], [], Never, PLAIN;
            BITLSHIFT = "BITLSHIFT", Future, [Value, Value], [], Never, PLAIN;
            BITOR = "BITOR", Future, [Value, Value], [], Never, PLAIN;
            BITRSHIFT = "BITRSHIFT", Future, [Value, Value], [], Never, PLAIN;
            BITXOR = "BITXOR", Future, [Value, Value], [], Never, PLAIN;
            DEC2BIN = "DEC2BIN", Name, [ToolPak], [ToolPak], Never, PLAIN;
            DEC2HEX = "DEC2HEX", Name, [ToolPak], [ToolPak], Never, PLAIN;
            DEC2OCT = "DEC2OCT", Name, [ToolPak], [ToolPak], Never, PLAIN;
            DELTA = "DELTA", Name, [ToolPak], [ToolPak], Never, PLAIN;
            ERF = "ERF", Name, [ToolPak], [ToolPak], Never, PLAIN;
            ERF_PRECISE = "ERF.PRECISE", Future, [ToolPak], [], Never, PLAIN;
            ERFC = "ERFC", Name, [ToolPak], [], Never, PLAIN;
            ERFC_PRECISE = "ERFC.PRECISE", Future, [ToolPak], [], Never, PLAIN;
            GESTEP = "GESTEP", Name, [ToolPak], [ToolPak], Never, PLAIN;
            HEX2BIN = "HEX2BIN", Name, [ToolPak], [ToolPak], Never, PLAIN;
            HEX2DEC = "HEX2DEC", Name, [ToolPak], [], Never, PLAIN;
            HEX2OCT = "HEX2OCT", Name, [ToolPak], [ToolPak], Never, PLAIN;
            OCT2BIN = "OCT2BIN", Name, [ToolPak], [ToolPak], Never, PLAIN;
            OCT2DEC = "OCT2DEC", Name, [ToolPak], [], Never, PLAIN;
            OCT2HEX = "OCT2HEX", Name, [ToolPak], [ToolPak], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Complex in Module::Engineering => {
            COMPLEX = "COMPLEX", Name, [ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            IMABS = "IMABS", Name, [ToolPak], [], Never, PLAIN;
            IMAGINARY = "IMAGINARY", Name, [ToolPak], [], Never, PLAIN;
            IMARGUMENT = "IMARGUMENT", Name, [ToolPak], [], Never, PLAIN;
            IMCONJUGATE = "IMCONJUGATE", Name, [ToolPak], [], Never, PLAIN;
            IMCOS = "IMCOS", Name, [ToolPak], [], Never, PLAIN;
            IMCOSH = "IMCOSH", Future, [ToolPak], [], Never, PLAIN;
            IMCOT = "IMCOT", Future, [ToolPak], [], Never, PLAIN;
            IMCSC = "IMCSC", Future, [ToolPak], [], Never, PLAIN;
            IMCSCH = "IMCSCH", Future, [ToolPak], [], Never, PLAIN;
            IMDIV = "IMDIV", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            IMEXP = "IMEXP", Name, [ToolPak], [], Never, PLAIN;
            IMLN = "IMLN", Name, [ToolPak], [], Never, PLAIN;
            IMLOG10 = "IMLOG10", Name, [ToolPak], [], Never, PLAIN;
            IMLOG2 = "IMLOG2", Name, [ToolPak], [], Never, PLAIN;
            IMPOWER = "IMPOWER", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            IMPRODUCT = "IMPRODUCT", Name, [Range], [], InPart [Range], PLAIN;
            IMREAL = "IMREAL", Name, [ToolPak], [], Never, PLAIN;
            IMSEC = "IMSEC", Future, [ToolPak], [], Never, PLAIN;
            IMSECH = "IMSECH", Future, [ToolPak], [], Never, PLAIN;
            IMSIN = "IMSIN", Name, [ToolPak], [], Never, PLAIN;
            IMSINH = "IMSINH", Future, [ToolPak], [], Never, PLAIN;
            IMSQRT = "IMSQRT", Name, [ToolPak], [], Never, PLAIN;
            IMSUB = "IMSUB", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            IMSUM = "IMSUM", Name, [Range], [], InPart [Range], PLAIN;
            IMTAN = "IMTAN", Future, [ToolPak], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Bessel in Module::Engineering => {
            BESSELI = "BESSELI", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            BESSELJ = "BESSELJ", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            BESSELK = "BESSELK", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            BESSELY = "BESSELY", Name, [ToolPak, ToolPak], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Units in Module::Engineering => {
            CONVERT = "CONVERT", Name, [ToolPak, ToolPak, ToolPak], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Bytes in Module::Text => {
            ASC = "ASC", Name, [Value], [], Never, PLAIN;
            BAHTTEXT = "BAHTTEXT", Name, [Value], [], Never, PLAIN;
            DBCS = "DBCS", Name, [Value], [], Never, PLAIN;
            FINDB = "FINDB", Name, [Value, Value], [Value], Never, PLAIN;
            LEFTB = "LEFTB", Name, [Value], [Value], Never, PLAIN;
            LENB = "LENB", Name, [Value], [], Never, PLAIN;
            MIDB = "MIDB", Name, [Value, Value, Value], [], Never, PLAIN;
            REPLACEB = "REPLACEB", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            RIGHTB = "RIGHTB", Name, [Value], [Value], Never, PLAIN;
            SEARCHB = "SEARCHB", Name, [Value, Value], [Value], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Finance in Module::Finance => {
            CUMIPMT = "CUMIPMT", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [], Never,
                PLAIN;
            CUMPRINC = "CUMPRINC", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [], Never,
                PLAIN;
            DB = "DB", Name, [Value, Value, Value, Value], [Value], Never, PLAIN;
            DDB = "DDB", Name, [Value, Value, Value, Value], [Value], Never, PLAIN;
            DOLLARDE = "DOLLARDE", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            DOLLARFR = "DOLLARFR", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            EFFECT = "EFFECT", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            FVSCHEDULE = "FVSCHEDULE", Name, [ToolPak, Range], [], Never, PLAIN;
            ISPMT = "ISPMT", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            MIRR = "MIRR", Name, [Array, Value, Value], [], Never, PLAIN;
            NOMINAL = "NOMINAL", Name, [ToolPak, ToolPak], [], Never, PLAIN;
            NPER = "NPER", Name, [Value, Value, Value], [Value, Value], Never, PLAIN;
            PDURATION = "PDURATION", Future, [Value, Value, Value], [], Never, PLAIN;
            RRI = "RRI", Future, [Value, Value, Value], [], Never, PLAIN;
            SLN = "SLN", Name, [Value, Value, Value], [], Never, PLAIN;
            SYD = "SYD", Name, [Value, Value, Value, Value], [], Never, PLAIN;
            XIRR = "XIRR", Name, [Range, Range], [ToolPak], Never, PLAIN;
            XNPV = "XNPV", Name, [ToolPak, Range, Range], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Euro in Module::Finance => {
            EUROCONVERT = "EUROCONVERT", Name, [], [], InPart [Range], PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Depreciation in Module::Finance => {
            AMORDEGRC = "AMORDEGRC", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            AMORLINC = "AMORLINC", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            VDB = "VDB", Name, [Value, Value, Value, Value, Value], [Value, Value], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Securities in Module::Finance => {
            ACCRINT = "ACCRINT", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak, ToolPak], Never,
                PLAIN;
            ACCRINTM = "ACCRINTM", Name, [ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            COUPDAYBS = "COUPDAYBS", Name, [ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            COUPDAYS = "COUPDAYS", Name, [ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            COUPDAYSNC = "COUPDAYSNC", Name, [ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            COUPNCD = "COUPNCD", Name, [ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            COUPNUM = "COUPNUM", Name, [ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            COUPPCD = "COUPPCD", Name, [ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            DISC = "DISC", Name, [ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never, PLAIN;
            DURATION = "DURATION", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            INTRATE = "INTRATE", Name, [ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            MDURATION = "MDURATION", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            ODDFPRICE = "ODDFPRICE", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak],
                [ToolPak], Never,
                PLAIN;
            ODDFYIELD = "ODDFYIELD", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak],
                [ToolPak], Never,
                PLAIN;
            ODDLPRICE = "ODDLPRICE", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            ODDLYIELD = "ODDLYIELD", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            PRICE = "PRICE", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            PRICEDISC = "PRICEDISC", Name, [ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            PRICEMAT = "PRICEMAT", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            RECEIVED = "RECEIVED", Name, [ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            TBILLEQ = "TBILLEQ", Name, [ToolPak, ToolPak, ToolPak], [], Never, PLAIN;
            TBILLPRICE = "TBILLPRICE", Name, [ToolPak, ToolPak, ToolPak], [], Never, PLAIN;
            TBILLYIELD = "TBILLYIELD", Name, [ToolPak, ToolPak, ToolPak], [], Never, PLAIN;
            YIELD = "YIELD", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            YIELDDISC = "YIELDDISC", Name, [ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
            YIELDMAT = "YIELDMAT", Name,
                [ToolPak, ToolPak, ToolPak, ToolPak, ToolPak], [ToolPak], Never,
                PLAIN;
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Math in Module::Math => {
            CEILING_MATH = "CEILING.MATH", Future, [Value], [Value, Value], Never, PLAIN;
            COMBIN = "COMBIN", Name, [Value, Value], [], Never, PLAIN;
            COMBINA = "COMBINA", Future, [Value, Value], [], Never, PLAIN;
            FACT = "FACT", Name, [Value], [], Never, PLAIN;
            FACTDOUBLE = "FACTDOUBLE", Name, [ToolPak], [], Never, PLAIN;
            FLOOR_MATH = "FLOOR.MATH", Future, [Value], [Value, Value], Never, PLAIN;
            MULTINOMIAL = "MULTINOMIAL", Name, [Range], [], InPart [Range], LIST;
            PERMUT = "PERMUT", Name, [Value, Value], [], Never, PLAIN;
            PERMUTATIONA = "PERMUTATIONA", Future, [Value, Value], [], Never, PLAIN;
            SERIESSUM = "SERIESSUM", Name, [ToolPak, ToolPak, ToolPak, Range], [], Never, PLAIN;
            SQRTPI = "SQRTPI", Name, [ToolPak], [], Never, PLAIN;
            SUMSQ = "SUMSQ", Name, [Range], [], InPart [Range], LIST;
            SUMX2MY2 = "SUMX2MY2", Name, [Array, Array], [], Never, PLAIN;
            SUMX2PY2 = "SUMX2PY2", Name, [Array, Array], [], Never, PLAIN;
            SUMXMY2 = "SUMXMY2", Name, [Array, Array], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Matrices in Module::Math => {
            MDETERM = "MDETERM", Name, [Array], [], Never, PLAIN;
            MINVERSE = "MINVERSE", Name, [Array], [], Never, ARRAY;
            MMULT = "MMULT", Name, [Array, Array], [], Never, ARRAY;
            MUNIT = "MUNIT", Future, [Value], [], Never, ARRAY;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        RandomArray in Module::Math => {
            RANDARRAY = "RANDARRAY", Future, [], [Value, Value, Value, Value, Value], Never,
                Behaviour { again: Again::EveryTimeAtRandom, ..ARRAY };
        }
        #[expect(
            non_camel_case_types,
            clippy::upper_case_acronyms,
            reason = "variants spell the Excel names"
        )]
        Regression in Module::Stats => {
            FREQUENCY = "FREQUENCY", Name, [Array, Array], [], Never, ARRAY;
            GROWTH = "GROWTH", Name, [Array], [Array, Array, FirstUnmarked], Never, ARRAY;
            LINEST = "LINEST", Name, [Array], [Array, Array, FirstUnmarked], Never, ARRAY;
            LOGEST = "LOGEST", Name, [Array], [Array, Array, FirstUnmarked], Never, ARRAY;
            MODE_MULT = "MODE.MULT", Future, [Array], [], InPart [Array], ARRAY;
            PERCENTILE = "PERCENTILE", Name, [Range, Value], [], Never, LIST;
            PERCENTRANK = "PERCENTRANK", Name, [Range, Value], [Value], Never, LIST;
            PROB = "PROB", Name, [Array, Array, Value], [Value], Never, PLAIN;
            QUARTILE = "QUARTILE", Name, [Range, Value], [], Never, LIST;
            RANK = "RANK", Name, [Value, Reference], [Value], Never, PLAIN;
            TREND = "TREND", Name, [Array], [Array, Array, FirstUnmarked], Never, ARRAY;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Text in Module::Text => {
            ARRAYTOTEXT = "ARRAYTOTEXT", Future, [Range], [Value], Never, PLAIN;
            DOLLAR = "DOLLAR", Name, [Value], [Value], Never, PLAIN;
            FIXED = "FIXED", Name, [Value], [Value, Value], Never, PLAIN;
            REGEXEXTRACT = "REGEXEXTRACT", Future, [Value, Value], [Value, Value], Never, ARRAY;
            REGEXREPLACE = "REGEXREPLACE", Future, [Value, Value, Value], [Value, Value], Never,
                PLAIN;
            REGEXTEST = "REGEXTEST", Future, [Value, Value], [Value], Never, PLAIN;
            TEXTAFTER = "TEXTAFTER", Future, [Value, Range], [Value, Value, Value, Value], Never,
                PLAIN;
            TEXTBEFORE = "TEXTBEFORE", Future, [Value, Range], [Value, Value, Value, Value], Never,
                PLAIN;
            TEXTSPLIT = "TEXTSPLIT", Future,
                [Value, Range], [Range, Value, Value, FirstUnmarked], Never,
                ARRAY;
            USDOLLAR = "USDOLLAR", Name, [Value], [Value], Never, PLAIN;
            VALUETOTEXT = "VALUETOTEXT", Future, [Value], [Value], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Web in Module::Text => {
            ENCODEURL = "ENCODEURL", Future, [Value], [], Never, PLAIN;
            FILTERXML = "FILTERXML", Future, [Value, Value], [], Never, ARRAY;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Phonetic in Module::Text => {
            PHONETIC = "PHONETIC", Name, [Reference], [], Never, PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Reshape in Module::Array => {
            EXPAND = "EXPAND", Future, [Range, Value], [Value, FirstUnmarked], Never, ARRAY;
            HSTACK = "HSTACK", Future, [Range], [], InPart [Range], ARRAY;
            SORTBY = "SORTBY", Future, [Range, Range], [], InPart [Value, Range], ARRAY;
            TOCOL = "TOCOL", Future, [Range], [Value, Value], Never, ARRAY;
            TOROW = "TOROW", Future, [Range], [Value, Value], Never, ARRAY;
            VSTACK = "VSTACK", Future, [Range], [], InPart [Range], ARRAY;
            WRAPCOLS = "WRAPCOLS", Future, [Range, Value], [Value], Never, ARRAY;
            WRAPROWS = "WRAPROWS", Future, [Range, Value], [Value], Never, ARRAY;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        PivotData in Module::Pivot => {
            GETPIVOTDATA = "GETPIVOTDATA", Name, [Value, Range], [], InPart [Value, Value], PLAIN;
        }
        #[expect(clippy::upper_case_acronyms, reason = "variants spell the Excel names")]
        Lambda in Module::Lambda => {
            BYCOL = "BYCOL", Future, [Range], [Range], Never, ARRAY;
            BYROW = "BYROW", Future, [Range], [Range], Never, ARRAY;
            ISOMITTED = "ISOMITTED", Future, [Range], [], Never, PLAIN;
            LAMBDA = "LAMBDA", Future, [Range], [], InPart [Range],
                Behaviour { may_be_reference: true, ..PLAIN };
            MAKEARRAY = "MAKEARRAY", Future, [Value, Value, Range], [], Never, ARRAY;
            MAP = "MAP", Future, [Range, Range], [], InPart [Range], ARRAY;
            REDUCE = "REDUCE", Future, [Value, Range, Range], [], Never,
                Behaviour { gives: Gives::LambdaResult, may_be_reference: true, ..PLAIN };
            SCAN = "SCAN", Future, [FirstUnmarked, Range, Range], [], Never, ARRAY;
        }
        #[expect(non_camel_case_types, reason = "variants spell the Excel names")]
        ForecastEts in Module::Forecast => {
            FORECAST_ETS = "FORECAST.ETS", Future,
                [Value, Range, Range], [Value, Value, Value], Never,
                PLAIN;
            FORECAST_ETS_CONFINT = "FORECAST.ETS.CONFINT", Future,
                [Value, Range, Range], [Value, Value, Value, Value], Never,
                PLAIN;
            FORECAST_ETS_SEASONALITY = "FORECAST.ETS.SEASONALITY", Future,
                [Range, Range], [Value, Value], Never,
                PLAIN;
            FORECAST_ETS_STAT = "FORECAST.ETS.STAT", Future,
                [Range, Range, Value], [Value, Value, Value], Never,
                PLAIN;
        }
    }
}
