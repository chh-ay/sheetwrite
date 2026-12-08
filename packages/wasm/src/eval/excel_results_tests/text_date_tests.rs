//! Text, date, time and calendar results checked against Excel.

use super::*;

/// Text functions count code points, not bytes; their boundaries, locale
/// rules and output limit.
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn text_functions() {
    let over_limit = "a".repeat(16 * 1024 * 1024 + 1);
    assert_results_on(
        &[
            &["a", "=#REF!", over_limit.as_str()],
            &[""],
            &["=TRUE()"],
            &["2"],
        ],
        &[
            ("=TEXTJOIN(\"|\",TRUE,A1:A4)", "a|TRUE|2"),
            ("=TEXTJOIN(\",\",FALSE,B1)", "#REF!"),
            ("=LEFT(\"café😀ü\",4)", "café"),
            ("=LEFT(\"café😀ü\",0)", ""),
            ("=LEFT(\"café😀ü\",99)", "café😀ü"),
            ("=LEFT(\"café😀ü\")", "c"),
            ("=RIGHT(\"café😀ü\",2)", "😀ü"),
            ("=RIGHT(\"café😀ü\")", "ü"),
            ("=RIGHT(\"café😀ü\",0)", ""),
            ("=RIGHT(\"café😀ü\",99)", "café😀ü"),
            ("=TYPE(LEFT(\"café😀ü\",0))", "2"),
            ("=MID(\"café😀ü\",4,2)", "é😀"),
            ("=MID(\"café😀ü\",6,9)", "ü"),
            ("=MID(\"café😀ü\",7,1)", ""),
            ("=MID(\"café😀ü\",9,1)", ""),
            ("=MID(12.5,2,2)", "2."),
            ("=SUBSTITUTE(\"😀a😀a\",\"😀\",\"é\",2)", "😀aéa"),
            ("=REPLACE(\"a😀ç\",2,1,\"ZZ\")", "aZZç"),
            ("=REPLACE(\"a😀ç\",4,99,\"!\")", "a😀ç!"),
            ("=SUBSTITUTE(\"abc\",\"\",\"x\")", "abc"),
            ("=SUBSTITUTE(\"abc\",\"a\",\"x\",0)", "#VALUE!"),
            ("=FIND(\"😀\",\"é😀z\")", "2"),
            ("=SEARCH(\"BAR\",\"xxBarista\")", "3"),
            ("=SEARCH(\"a?c\",\"--A😀C--\")", "3"),
            ("=SEARCH(\"~*\",\"a*b\")", "2"),
            ("=SEARCH(\"b*r\",\"xxBarista\")", "3"),
            ("=FIND(\"a\",\"abc\",5)", "#VALUE!"),
            ("=FIND(\"\",\"abc\",4)", "4"),
            ("=FIND(\"bar\",\"Bar\")", "#VALUE!"),
            ("=FIND(\"abcdef\",\"abc\")", "#VALUE!"),
            // 2,000 x 2,001 comparisons is past the search budget.
            ("=FIND(REPT(\"b\",2000),REPT(\"a\",2001))", "#NUM!"),
            ("=VALUE(\"1,234.5%\")", "12.345±1.2345E-11"),
            (
                "=NUMBERVALUE(\" 1.234,5 %% \",\",\",\".\")",
                "0.12345±1E-12",
            ),
            ("=NUMBERVALUE(\"1 234,5\",\",\",\" \")", "1234.5±1.2345E-9"),
            ("=NUMBERVALUE(\"1,2,3\",\",\",\".\")", "#VALUE!"),
            ("=NUMBERVALUE(\"1,2.3\",\",\",\".\")", "#VALUE!"),
            // The NUMBERVALUE page: empty text is 0. VALUE and TEXT read an
            // empty cell as 0.
            ("=NUMBERVALUE(A2)", "0"),
            ("=NUMBERVALUE(\" \")", "0"),
            ("=VALUE(A2)", "0"),
            ("=TEXT(A2,\"0.0\")", "0.0"),
            (
                "=CLEAN(\"a\"&CHAR(1)&\"b\"&CHAR(31)&\"c\"&CHAR(127))",
                "abc\u{7f}",
            ),
            ("=CLEAN(C1)", "#NUM!"),
            ("=REPT(\"\",9223372036854775807)", ""),
            ("=REPT(\"ab\",8388609)", "#NUM!"),
            ("=REPT(\"a\",-1)", "#VALUE!"),
            ("=CHAR(0)", "#VALUE!"),
            ("=CHAR(256)", "#VALUE!"),
            ("=UNICHAR(128512)", "😀"),
            ("=UNICHAR(55296)", "#VALUE!"),
            ("=CODE(\"é\")", "233"),
            ("=CODE(\"\")", "#VALUE!"),
            ("=UNICODE(\"😀\")", "128512"),
            ("=CODE(CHAR(1))", "1"),
            ("=CODE(CHAR(233))", "233"),
            ("=CODE(CHAR(255))", "255"),
            ("=UNICODE(UNICHAR(1114111))", "1114111"),
            ("=UPPER(\"straße\")", "STRASSE"),
            ("=LOWER(\"İ\")", "i\u{307}"),
            ("=CONCAT(\"A\",1,TRUE)", "A1TRUE"),
            ("=CONCATENATE(\"x\",\"y\")", "xy"),
            ("=\"Hello \"\"Q\"\"\"", "Hello \"Q\""),
        ],
    );
}

/// Serials keep Excel's 1900 leap day; times wrap and parse with a meridiem
/// or a date; month arithmetic clamps; weekday, week number and workday
/// tables; day-count conventions.
#[test]
fn date_and_time_functions() {
    assert_results_on(
        &[&["=DATE(2024,1,8)"], &["=DATE(2024,1,8)"]],
        &[
            ("=DAY(59)", "28"),
            ("=DAY(60)", "29"),
            ("=MONTH(60)", "2"),
            ("=DAY(61)", "1"),
            ("=DAY(9223372036854775807)", "#NUM!"),
            ("=DATE(1900,1,1)", "1"),
            ("=DATE(1900,2,29)", "60"),
            ("=DATE(1900,3,1)", "61"),
            ("=DATE(1900,1,60)", "60"),
            ("=DATE(2024,2,29)", "45351"),
            ("=DATE(2024,13,1)", "45658"),
            ("=DATEVALUE(\"2024-02-29\")", "45351"),
            ("=TEXT(DATE(2024,2,29),\"yyyy-mm-dd\")", "2024-02-29"),
            ("=YEAR(DATE(9999,12,31))", "9999"),
            ("=DAY(DATE(9999,12,31))", "31"),
            ("=DATE(9.2E18,-9.2E18,-9.2E18)", "#NUM!"),
            (
                "=DATE(9223372036854775807,-9223372036854775808,-9223372036854775808)",
                "#NUM!",
            ),
            ("=DATE(-768614336404559616,-9223372036854775808,1)", "#NUM!"),
            ("=TIME(25,1,2)", "0.04238425925925926±1E-15"),
            ("=TIME(-1,0,0)", "#NUM!"),
            ("=TIMEVALUE(\"12:30 PM\")", "~0.520833333333333"),
            ("=HOUR(\"12:30 AM\")", "0"),
            ("=MINUTE(\"23:59:58\")", "59"),
            ("=SECOND(\"23:59:58\")", "58"),
            ("=HOUR(\"2024-06-01 14:00\")", "14"),
            ("=TIMEVALUE(\"2024-06-01T14:00\")", "~0.583333333333333"),
            ("=TIMEVALUE(\"not-a-date 14:00\")", "#VALUE!"),
            ("=TIMEVALUE(\"2024-02-30 14:00\")", "#VALUE!"),
            ("=TIMEVALUE(\"2024-06-01 junk 14:00\")", "#VALUE!"),
            ("=HOUR(\"not-a-date 14:00\")", "#VALUE!"),
            ("=HOUR(\"2024-02-30 14:00\")", "#VALUE!"),
            ("=HOUR(\"2024-06-01 junk 14:00\")", "#VALUE!"),
            ("=EDATE(DATE(2024,1,31),1)=DATE(2024,2,29)", "TRUE"),
            ("=EOMONTH(DATE(2024,1,31),1)=DATE(2024,2,29)", "TRUE"),
            ("=EDATE(0,-1)", "#NUM!"),
            ("=WEEKDAY(DATE(2024,1,1),2)", "1"),
            ("=WEEKDAY(DATE(2024,1,1),3)", "0"),
            ("=WEEKDAY(DATE(2024,1,1),12)", "7"),
            ("=WEEKDAY(DATE(2024,1,1),4)", "#NUM!"),
            ("=WEEKDAY(1)", "1"),
            ("=WEEKDAY(59)", "3"),
            ("=WEEKDAY(60)", "4"),
            ("=WEEKDAY(61)", "5"),
            ("=WORKDAY(1,1)", "2"),
            ("=WORKDAY(59,1)", "60"),
            ("=WEEKNUM(1)", "1"),
            ("=WEEKNUM(60)", "9"),
            // Serial 0, and an empty cell, is the Saturday before week 1.
            ("=WEEKNUM(0)", "0"),
            ("=WEEKNUM(A3)", "0"),
            ("=WEEKNUM(0,2)", "1"),
            ("=WEEKNUM(DATE(2024,1,1),21)", "1"),
            ("=NETWORKDAYS(59,61)", "3"),
            // A1:A2 hold the same holiday twice: Monday, January 8, 2024.
            ("=WORKDAY(DATE(2024,1,5),1,A1:A2)=DATE(2024,1,9)", "TRUE"),
            ("=WORKDAY(DATE(2024,1,9),-1,A1:A2)=DATE(2024,1,5)", "TRUE"),
            ("=NETWORKDAYS(DATE(2024,1,5),DATE(2024,1,9),A1:A2)", "2"),
            ("=NETWORKDAYS(DATE(2024,1,9),DATE(2024,1,5),A1:A2)", "-2"),
            ("=WORKDAY(DATE(2024,1,5),3000000)", "#NUM!"),
            ("=DAYS(DATE(2024,2,28),DATE(2023,2,28))", "365"),
            ("=YEARFRAC(DATE(2023,2,28),DATE(2024,2,28),1)", "1±1E-15"),
            ("=DAYS360(DATE(2023,2,28),DATE(2024,2,28))", "358"),
            ("=DAYS360(DATE(2024,1,31),DATE(2024,2,29),TRUE)", "29"),
        ],
    );
}

/// Verified in Excel 16.0.20625: EDATE and EOMONTH treat February 1900 as a
/// month without the leap day, serial 0 is the day before January 1, 1900,
/// and WEEKNUM's ISO type starts week 1 on the first Monday of 1900.
#[test]
fn month_arithmetic_and_week_numbers_around_serial_0() {
    assert_results(&[
        ("=EOMONTH(1,1)", "59"),
        ("=EOMONTH(60,0)", "59"),
        ("=EOMONTH(0,0)", "31"),
        ("=EOMONTH(0,1)", "59"),
        ("=EDATE(31,1)", "59"),
        ("=EDATE(60,0)", "59"),
        ("=EDATE(60,1)", "89"),
        ("=EDATE(90,-1)", "59"),
        ("=EDATE(0,1)", "31"),
        ("=WEEKNUM(1,21)", "52"),
        ("=WEEKNUM(8,21)", "1"),
    ]);
}

/// The NETWORKDAYS.INTL, WORKDAY.INTL, ISOWEEKNUM and DATEDIF examples,
/// holidays, weekend masks, reversed dates, the 1900 leap day and errors.
#[cfg(feature = "analysis")]
#[test]
fn calendar_functions() {
    assert_results_on(
        &[&["62", "-1"], &["62"], &["64"]],
        &[
            ("=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,1,31))", "22"),
            ("=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,1,31),7)", "23"),
            ("=WORKDAY.INTL(DATE(2012,1,1),90,11)", "41013"),
            ("=ISOWEEKNUM(DATE(2012,3,9))", "10"),
            ("=DATEDIF(DATE(2001,1,1),DATE(2003,1,1),\"Y\")", "2"),
            ("=DATEDIF(DATE(2001,6,1),DATE(2002,8,15),\"D\")", "440"),
            ("=NETWORKDAYS.INTL(61,67,\"0000011\",A1:A3)", "4"),
            ("=NETWORKDAYS.INTL(67,61,1,A1:A3)", "-4"),
            ("=WORKDAY.INTL(61,1,1,A1:A3)", "65"),
            ("=WORKDAY.INTL(65,-1,1,A1:A3)", "61"),
            ("=NETWORKDAYS.INTL(59,61,\"0000000\")", "3"),
            ("=DATEDIF(59,61,\"D\")", "2"),
            ("=DATEDIF(60,61,\"MD\")", "1"),
            ("=ISOWEEKNUM(DATE(2021,1,1))", "53"),
            ("=DATEDIF(DATE(2020,2,29),DATE(2021,2,28),\"M\")", "11"),
            ("=DATEDIF(DATE(2020,2,29),DATE(2021,3,1),\"YM\")", "0"),
            ("=DATEDIF(DATE(2020,6,1),DATE(2022,8,15),\"YD\")", "75"),
            ("=DATEDIF(\"2001/6/1\",\"2002/8/15\",\"YD\")", "75"),
            ("=ISOWEEKNUM(0)", "52"),
            ("=NETWORKDAYS.INTL(1,7,\"1111111\")", "0"),
            ("=DATEDIF(0,366,\"YD\")", "0"),
            ("=NETWORKDAYS.INTL(1,5,0)", "#NUM!"),
            ("=NETWORKDAYS.INTL(1,5,\"000001\")", "#VALUE!"),
            ("=WORKDAY.INTL(1,1,\"1111111\")", "#VALUE!"),
            ("=WORKDAY.INTL(1,-2)", "#NUM!"),
            ("=DATEDIF(2,1,\"D\")", "#NUM!"),
            ("=DATEDIF(1,2,\"Q\")", "#NUM!"),
            ("=ISOWEEKNUM(-1)", "#NUM!"),
            ("=NETWORKDAYS.INTL(1,5,1,B1)", "#NUM!"),
            // Verified in Excel 16.0.20625: serial 1 is a Sunday.
            ("=ISOWEEKNUM(1)", "52"),
            ("=ISOWEEKNUM(8)", "1"),
            ("=ISOWEEKNUM(0)", "52"),
        ],
    );
}

/// The TEXTBEFORE, TEXTAFTER, FIXED, DOLLAR, VALUETOTEXT, ARRAYTOTEXT,
/// TEXTSPLIT and REGEX examples, delimiter options, documented errors, and
/// the regex-lite features the engine refuses.
#[cfg(feature = "analysis")]
#[expect(clippy::too_many_lines, reason = "one table of formula cases")]
#[test]
fn analysis_text_functions() {
    assert_results_on(
        &[&[",", "say \"hi\"", "2"], &[";", "=TRUE()"]],
        &[
            (
                r#"=TEXTBEFORE("Little red Riding Hood's red hood","red",2)"#,
                "Little red Riding Hood's ",
            ),
            (
                r#"=TEXTBEFORE("Little red Riding Hood's red hood","red",-2)"#,
                "Little ",
            ),
            (r#"=TEXTAFTER("a-b-c","-",-1)"#, "c"),
            (r#"=TEXTBEFORE("Socrates"," ",,,1)"#, "Socrates"),
            (r#"=TEXTAFTER("Socrates"," ",,,1)"#, ""),
            (r#"=TEXTBEFORE("ABCdef","c",,1)"#, "AB"),
            (r#"=TEXTAFTER("éÉend","é",2,1)"#, "end"),
            (r#"=TEXTBEFORE("abc","",-1)"#, "abc"),
            (r#"=TEXTAFTER("abc","",-1)"#, ""),
            (r#"=TEXTBEFORE("","x")"#, "#N/A"),
            (r#"=TEXTBEFORE("a","x",,,, "missing")"#, "missing"),
            (r#"=TEXTAFTER("a-b","-",,,,1/0)"#, "b"),
            // An array of delimiters: the first match of any of them counts.
            (r#"=TEXTBEFORE("Jones, Bob",{", ",","})"#, "Jones"),
            (r#"=TEXTAFTER("Jones,Bob",{", ",","})"#, "Bob"),
            (r#"=TEXTBEFORE("a-b c",{" ","-"},2)"#, "a-b"),
            (r#"=TEXTAFTER("a-b c",{" ","-"},-1)"#, "c"),
            (r#"=TEXTAFTER("a-b c",{"x","y"},,,,"none")"#, "none"),
            ("=FIXED(1234.567,1)", "1,234.6"),
            ("=FIXED(1234.567,-1,TRUE)", "1230"),
            ("=DOLLAR(-1234.567,2)", "($1,234.57)"),
            ("=FIXED(1.005,2)", "1.01"),
            ("=DOLLAR(2.675)", "$2.68"),
            (r#"=VALUETOTEXT("a""b",1)"#, "\"a\"\"b\""),
            ("=VALUETOTEXT(1/0)", "#DIV/0!"),
            (r#"=TEXTBEFORE("abc","x",0)"#, "#VALUE!"),
            (r#"=TEXTBEFORE("abc","x",4)"#, "#VALUE!"),
            (r#"=TEXTBEFORE("abc","x")"#, "#N/A"),
            (r#"=TEXTAFTER("a-b","-",2)"#, "#N/A"),
            (r#"=TEXTBEFORE("abc","b",,2)"#, "#VALUE!"),
            (r#"=TEXTAFTER("abc","b",,,2)"#, "#VALUE!"),
            (r#"=TEXTSPLIT("a","")"#, "#VALUE!"),
            (r#"=TEXTSPLIT("a",",",,,2)"#, "#VALUE!"),
            (r#"=REGEXEXTRACT("abc","[0-9]+")"#, "#N/A"),
            (r#"=REGEXEXTRACT("abc","a",3)"#, "#VALUE!"),
            (r#"=REGEXTEST("abc","[")"#, "#VALUE!"),
            (r#"=REGEXTEST("ab","a(?=b)")"#, "#VALUE!"),
            (r#"=REGEXEXTRACT("aa","(a)\1")"#, "#VALUE!"),
            (r#"=REGEXREPLACE("ab","(?<=a)b","c")"#, "#VALUE!"),
            (r#"=REGEXTEST("a","a",2)"#, "#VALUE!"),
            ("=FIXED(1,128)", "#VALUE!"),
            ("=DOLLAR(1,2,TRUE)", "#VALUE!"),
            ("=VALUETOTEXT(1,2)", "#VALUE!"),
            ("=VALUETOTEXT(1,0.5)", "#VALUE!"),
            (r#"=REGEXEXTRACT("a","a",1.5)"#, "#VALUE!"),
            (r#"=REGEXTEST("a","a",0.5)"#, "#VALUE!"),
            ("=ARRAYTOTEXT(A1:A2,2)", "#VALUE!"),
            (r#"=REGEXREPLACE("aaa","a",REPT("x",32767))"#, "#VALUE!"),
            // regex-lite has no Unicode classes or Unicode case folding:
            // https://docs.rs/regex-lite/0.1.9/regex_lite/#differences-with-the-regex-crate
            (r#"=REGEXTEST("é","\p{L}")"#, "#VALUE!"),
            (r#"=REGEXEXTRACT("é","\P{L}")"#, "#VALUE!"),
            (r#"=REGEXTEST("É","é",1)"#, "#VALUE!"),
            (r#"=REGEXTEST("É","(?i)é")"#, "#VALUE!"),
            (r#"=REGEXREPLACE("É","\x{e9}","e",,1)"#, "#VALUE!"),
            (r#"=REGEXTEST("é","é")"#, "TRUE"),
            (r#"=REGEXTEST("É","é")"#, "FALSE"),
            (r#"=REGEXTEST("AB","(?i)ab")"#, "TRUE"),
            (r#"=REGEXTEST("Ab","(?-i)ab",1)"#, "FALSE"),
            (r#"=REGEXEXTRACT("Zé9","(?:[a-z]+)",0,1)"#, "Z"),
            (r#"=REGEXEXTRACT("éabc","\w+")"#, "abc"),
            (r#"=REGEXEXTRACT("١2","\d+")"#, "2"),
            ("=REGEXEXTRACT(\"\u{a0} \",\"\\s+\")", " "),
            (
                r#"=ARRAYTOTEXT(REGEXEXTRACT("DylanWilliams","[A-Z][a-z]+",1),1)"#,
                r#"{"Dylan";"Williams"}"#,
            ),
            (
                r#"=ARRAYTOTEXT(REGEXEXTRACT("12-ab","([0-9]+)-([a-z]+)",2),1)"#,
                r#"{"12","ab"}"#,
            ),
            (r#"=REGEXEXTRACT("DylanWilliams","[A-Z][a-z]+")"#, "Dylan"),
            (
                r#"=REGEXREPLACE("a1 a2 a3","a([0-9])","b$1",2)"#,
                "a1 b2 a3",
            ),
            (r#"=REGEXREPLACE("a1 a2 a3","a[0-9]","x",-1)"#, "a1 a2 x"),
            (r#"=REGEXREPLACE("a1 a2","a[0-9]","x")"#, "x x"),
            (r#"=REGEXREPLACE("abc","x","y")"#, "abc"),
            (r#"=REGEXTEST("Ab","ab")"#, "FALSE"),
            (r#"=REGEXTEST("Ab","ab",1)"#, "TRUE"),
            (
                r#"=ARRAYTOTEXT(REGEXEXTRACT("ab","(a)(z)?(b)",2),1)"#,
                r#"{"a","","b"}"#,
            ),
            (
                r#"=ISTEXT(INDEX(REGEXEXTRACT("ab","(a)(z)?(b)",2),1,2))"#,
                "TRUE",
            ),
            (
                r#"=REGEXREPLACE("SoniaBrown","([A-Z][a-z]+)([A-Z][a-z]+)","$2, $1")"#,
                "Brown, Sonia",
            ),
            (r#"=REGEXREPLACE("a2","a([0-9])","$1x")"#, "2x"),
            (r#"=REGEXREPLACE("a2","a([0-9])","$$$1")"#, "$2"),
            (
                r#"=ARRAYTOTEXT(TEXTSPLIT("a,b;c",A1:A2),1)"#,
                r#"{"a","b","c"}"#,
            ),
            (
                r#"=ARRAYTOTEXT(TEXTSPLIT("a,b;c",",",";"),1)"#,
                r#"{"a","b";"c",#N/A}"#,
            ),
            (
                r#"=ARRAYTOTEXT(TEXTSPLIT("a,,b;c",",",";",TRUE,0,"pad"),1)"#,
                r#"{"a","b";"c","pad"}"#,
            ),
            (
                r#"=ARRAYTOTEXT(TEXTSPLIT("aXbxc","x",,FALSE,1),1)"#,
                r#"{"a","b","c"}"#,
            ),
            ("=ARRAYTOTEXT(B1:C2,1)", r#"{"say ""hi""",2;TRUE,}"#),
            ("=ARRAYTOTEXT(B1:C2)", "say \"hi\", 2, TRUE, "),
            // Verified in Excel 16.0.20625: empty text, and a single error.
            (r#"=TEXTSPLIT("",",")"#, "#VALUE!"),
            (r#"=TEXTAFTER(""," ")"#, "#N/A"),
            (r#"=TEXTBEFORE(""," ",,,1)"#, "#N/A"),
            (r#"=TEXTAFTER("","")"#, ""),
            (r#"=TEXTAFTER(""," ",,,,"none")"#, "none"),
            (r#"=TEXTAFTER(""," ",-1)"#, "#VALUE!"),
            ("=ARRAYTOTEXT(1/0,1)", "#DIV/0!"),
            ("=ARRAYTOTEXT({1,2}/0)", "#DIV/0!, #DIV/0!"),
        ],
    );
}
