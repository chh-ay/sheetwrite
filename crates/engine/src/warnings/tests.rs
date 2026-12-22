//! Excel's marks for the same cells, recorded in Excel 16. A cell is written as
//! `A1: =SUM(B1:B2)`; an apostrophe starts a text.

use super::*;
use crate::calc::parse_a1;

type Case = (&'static str, &'static str);

pub(super) fn cell_at(address: &str) -> (usize, usize) {
    let place = parse_a1(address).unwrap();
    (usize_from_u32(place.row), usize_from_u32(place.column))
}

pub(super) fn store_of(description: &str) -> CellStore {
    let mut store = CellStore::new();
    let sheet = store.add_sheet(26, 120);
    let other = store.add_sheet(26, 120);
    store.set_sheet_name(sheet, "one", "Sheet1");
    store.set_sheet_name(other, "two", "S2");

    for part in description.split(" | ") {
        let (address, content) = part.split_once(": ").unwrap();
        let (target, cell) = match address.split_once('!') {
            Some((_, cell)) => (other, cell),
            None => (sheet, address),
        };
        let (row, column) = cell_at(cell);

        if content.starts_with('=') {
            store.set_formula(target, row, column, content, 0);
        } else if let Some(text) = content.strip_prefix('\'') {
            store.set_string(target, row, column, text, 0);
        } else if let Ok(number) = content.parse() {
            store.set_number(target, row, column, number, 0);
        } else if content == "TRUE" {
            store.set_bool(target, row, column, true, 0);
        } else {
            let error = if content == "#N/A" {
                FormulaError::Na
            } else {
                FormulaError::DivZero
            };
            store.set_error(target, row, column, u32::try_from(error.slot()).unwrap(), 0);
        }
    }

    store.recompute(sheet);
    store
}

fn marked(description: &str, warning: Warning) -> Vec<&str> {
    let store = store_of(description);

    description
        .split(" | ")
        .map(|part| part.split_once(": ").unwrap().0)
        .filter(|address| {
            let (sheet, cell) = address
                .split_once('!')
                .map_or((0, *address), |(_, cell)| (1, cell));
            let (row, column) = cell_at(cell);
            let line = |index: usize| [u32::try_from(index).unwrap()];
            store.get_warnings(sheet, &line(row), &line(column), warning.bit())
                == Some(vec![warning.number()])
        })
        .collect()
}

#[track_caller]
fn assert_marks(cases: &[Case], warning: Warning) {
    let wrong: Vec<_> = cases
        .iter()
        .filter_map(|&(description, expected)| {
            let mut found = marked(description, warning);
            let mut cells: Vec<_> = expected.split_whitespace().collect();
            found.sort_unstable();
            cells.sort_unstable();
            (found != cells).then_some((description, expected, found))
        })
        .collect();

    assert!(
        wrong.is_empty(),
        "{} of {}: {wrong:#?}",
        wrong.len(),
        cases.len()
    );
}

const NUMBER_TEXTS: &[&str] = &[
    "5",
    "0",
    " 5",
    "5 ",
    " 5 ",
    "1,234",
    "1.5",
    ".5",
    "5.",
    "+5",
    "-5",
    "(5)",
    "50%",
    "%50",
    "50 %",
    "$5",
    "$-5",
    "€5",
    "5 €",
    "1e3",
    "1E+3",
    "1 1/2",
    "0005",
    "1234567890123456",
    "12345678901234567890123",
    "٥",
    "$ 5",
    "1,234,567",
    "1,2345",
    "$ 5 ",
    "-$5",
    "5 %",
    "1 1/2 ",
    "0 1/2",
    "1e3%",
    "1,234.5",
    "1,234.",
];

const OTHER_TEXTS: &[&str] = &[
    "\u{a0}5",
    "1,23",
    "1234,5",
    "1.234,5",
    "--5",
    "(-5)",
    "5-",
    "5$",
    "£5",
    "1e400",
    "1/2",
    "1/2/2024",
    "1/2/24",
    "2024-01-02",
    "12:30",
    "TRUE",
    "abc",
    "5a",
    "a5",
    "1 000",
    "1 2",
    "５",
    "½",
    "−5",
    "5\n",
    "0x10",
    "1_000",
    "1'000",
    "'5",
    "#N/A",
    "",
    "  ",
    "5e",
    "1.2.3",
    "1,,2",
    ",5",
    "5 USD",
    "1d3",
    "1/2/99",
    "01/02/24",
    "1-2-24",
    "Jan 24",
    "1-Jan-24",
    "Jan 1, 24",
    "1 January 24",
    "24/1/2",
    "1/24",
    "1/2/024",
    "1/2/24 3:04",
    "3:04",
    "13/13/24",
    "2/30/24",
    "Jan-24",
    "'24",
    " 1/2/24",
    "1/2/24 ",
    "1.2.24",
    "1/2/29",
    "1/2/30",
    "1/2/5",
    "3/4/05",
    "1/2/0",
    "Jan 5, 4",
    "5 Jan 4",
    "Jan 5 24",
    "5/Jan/24",
    "1/2/ 24",
    " 1/2/24 ",
    "1/2/24,",
    "2/29/23",
    "2/29/24",
    "12/31/99",
    "0/1/24",
    "1 - 2 - 24",
    "1/2-24",
    "jan-1-24",
    "5.5.",
    "12,34,567",
    "-(5)",
    "%5%",
    "€",
    "+",
    "5e+",
    "1E-400",
    "$1,23",
    "(5",
    "5)",
    "+-5",
    "1 32768/2",
];

#[test]
fn marks_text_that_is_a_number() {
    let is_marked =
        |text: &&&str| !marked(&format!("A1: '{text}"), Warning::NumberAsText).is_empty();

    let missed: Vec<_> = NUMBER_TEXTS
        .iter()
        .filter(|text| !is_marked(text))
        .collect();
    let wrong: Vec<_> = OTHER_TEXTS.iter().filter(is_marked).collect();
    assert!(
        missed.is_empty() && wrong.is_empty(),
        "missed {missed:?}, wrong {wrong:?}"
    );
}

const SHORT_YEARS: &[&str] = &[
    "1/2/24",
    "1/2/99",
    "01/02/24",
    "1-2-24",
    "1-Jan-24",
    "Jan 1, 24",
    "1 January 24",
    " 1/2/24",
    "1/2/29",
    "1/2/30",
    "1/2/5",
    "3/4/05",
    "1/2/0",
    "Jan 5, 4",
    "5 Jan 4",
    "Jan 5 24",
    "5/Jan/24",
    "2/29/24",
    "12/31/99",
    "1/2-24",
    "jan-1-24",
];

const OTHER_DATES: &[&str] = &[
    "5",
    "0",
    " 5",
    "5 ",
    " 5 ",
    "\u{a0}5",
    "1,234",
    "1,23",
    "1234,5",
    "1.234,5",
    "1.5",
    ".5",
    "5.",
    "+5",
    "-5",
    "--5",
    "(5)",
    "(-5)",
    "5-",
    "50%",
    "%50",
    "50 %",
    "$5",
    "5$",
    "$-5",
    "€5",
    "5 €",
    "£5",
    "1e3",
    "1E+3",
    "1e400",
    "1/2",
    "1 1/2",
    "1/2/2024",
    "2024-01-02",
    "12:30",
    "TRUE",
    "abc",
    "5a",
    "a5",
    "1 000",
    "1 2",
    "0005",
    "1234567890123456",
    "12345678901234567890123",
    "５",
    "٥",
    "½",
    "−5",
    "5\n",
    "0x10",
    "1_000",
    "1'000",
    "'5",
    "#N/A",
    "",
    "  ",
    "5e",
    "1.2.3",
    "1,,2",
    ",5",
    "$ 5",
    "5 USD",
    "1d3",
    "Jan 24",
    "24/1/2",
    "1/24",
    "1/2/024",
    "1/2/24 3:04",
    "3:04",
    "13/13/24",
    "2/30/24",
    "Jan-24",
    "'24",
    "1/2/24 ",
    "1.2.24",
    "1/2/ 24",
    " 1/2/24 ",
    "1/2/24,",
    "2/29/23",
    "0/1/24",
    "1 - 2 - 24",
    "5.5.",
    "1,234,567",
    "1,2345",
    "12,34,567",
    "$ 5 ",
    "-$5",
    "-(5)",
    "5 %",
    "%5%",
    "1 1/2 ",
    "0 1/2",
    "1e3%",
    "€",
    "+",
    "5e+",
    "1E-400",
    "1,234.5",
    "1,234.",
    "$1,23",
    "(5",
    "5)",
    "+-5",
    "1 32768/2",
];

const SHORT_YEARS_IN_FORMULAS: Case = (
    "A1: '1/2/24 | B1: =\"1/2/24\" | B2: =\"1/2/99\" | B3: =\"01/02/24\" | B4: =\"1-2-24\" | B5: =\"1-Jan-24\" | B6: =\"Jan 1, 24\" | B7: =\"1 January 24\" | B8: =\" 1/2/24\" | B9: =\"1/2/29\" | B10: =\"1/2/30\" | B11: =DATEVALUE(\"1/2/24\") | B12: =YEAR(\"1/2/24\") | B13: =\"1/2/24\"+0 | B14: =IF(TRUE,\"1/2/24\",1) | B15: =\"1/2/24\"&\"\" | B16: =\"1/2/2024\" | B17: =\"Jan 24\" | B18: =\"24/1/2\" | B19: =\"1/24\" | B20: =\"1/2/024\" | C1: =\"1/2/24 3:04\" | C2: =\"3:04\" | C3: =\"13/13/24\" | C4: =\"2/30/24\" | C5: =\"Jan-24\" | C6: =\"'24\" | C7: =\"1/2/24 \" | C8: =\"1.2.24\" | C9: =DATEVALUE(\"1/2/2024\") | C10: =A1 | C11: =A1+0 | C12: =DATEVALUE(A1) | C13: =IF(A1=1,NA(),1) | C14: =IF(TRUE,NA()) | C15: =NA()+0 | C16: =-NA() | C17: =IFERROR(NA(),NA()) | C18: =A1&\"x 1/2/24\" | C19: =SUM({\"1/2/24\",1}) | C20: =(NA()) | D1: =+NA()",
    "B1 B2 B3 B4 B5 B6 B7 B8 B9 B10 B11 B12 B13 B14 B15",
);

#[test]
fn marks_dates_with_a_short_year() {
    let is_marked = |text: &&&str| !marked(&format!("A1: '{text}"), Warning::ShortYear).is_empty();

    let missed: Vec<_> = SHORT_YEARS.iter().filter(|text| !is_marked(text)).collect();
    let wrong: Vec<_> = OTHER_DATES.iter().filter(is_marked).collect();
    assert!(
        missed.is_empty() && wrong.is_empty(),
        "missed {missed:?}, wrong {wrong:?}"
    );

    let (formulas, expected) = SHORT_YEARS_IN_FORMULAS;
    let expected_cells = format!("A1 {expected}");
    assert_eq!(
        marked(formulas, Warning::ShortYear).join(" "),
        expected_cells
    );
}

const ERROR_VALUES: &[Case] = &[
    ("A1: =1/0 | A2: =NA() | A3: =#N/A | A4: =VALUE(\"a\") | A5: =#REF! | A6: =foo | A7: =SQRT(-1) | A9: =A1 | A10: =IFERROR(A1,1) | B1: #N/A | B2: #DIV/0! | C1: =SEQUENCE(3) | C2: 5 | E1: ={1;#N/A;3} | A11: =FILTER(D1:D2,D1:D2=9)", "A1 A3 A4 A5 A6 A7 A9 A11 C1"),
    ("A1: =NA()+1/0 | A2: =1/0+NA() | A3: =IF(FALSE,NA(),1/0) | A4: =IF(FALSE,NA(),#N/A) | A5: =IF(FALSE,NA(),MATCH(9,{1},0)) | A6: =MATCH(9,{1},0) | A7: =A6 | A8: =IFERROR(1/0,NA()) | A9: =Foo(NA())", "A2 A3 A6 A7 A9"),
];

#[test]
fn marks_formulas_with_an_error() {
    assert_marks(ERROR_VALUES, Warning::ErrorValue);
}

const INCONSISTENT: &[Case] = &[
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =A3*2 | C4: =A4*3 | C5: =A5*2 | B4: =A4*3 | D4: =B4*3", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =SUM(A3:B3) | C4: =AVERAGE(A4:B4) | C5: =SUM(A5:B5)", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =SUM(A3:B3) | C4: =SUM(A4:A4) | C5: =SUM(A5:B5)", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =A3*0.1 | C4: =A4*0.2 | C5: =A5*0.1", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =A3*$E$1 | C4: =A4*E1 | C5: =A5*$E$1", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =$A$1 | C4: =$A$1 | C5: =$A$2 | C6: =$A$1", "C5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =A3*2 | C4: 'abc | C5: =A5*2 | C6: =A6*3 | C7: =A7*2", "C6"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =SEQUENCE(1) | C4: =A4*3 | C5: =SEQUENCE(1)", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C4: =A4*3 | C3: =A3*2 | C5: =A5*2 | B4: =C4 | D4: =E4", "C4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | C3: =sum( A3:B3 ) | C4: =SUM(A4:B4) | C5: =SUM(A5:B5)", ""),
    ("A3: 1 | A4: 2 | A5: 3 | B3: =A3*2 | B4: =a4*3 | B5: =A5*2 | D3: =A3+1 | D4: =A4+1.0 | D5: =A5+1 | F3: =\"a\" | F4: =\"A\" | F5: =\"a\" | H3: =A3+Sheet1!A3 | H4: =A4+A4 | H5: =A5+Sheet1!A5 | L3: =+A3 | L4: =A4 | L5: =+A5", "B4 F4 L4"),
];

/// `S` and `X` are two formulas, `C` a number and `_` a blank cell; `!` is a mark.
const PATTERNS_DOWN: &str = "
    SSSSS .....  SSSSX .....  SSSS_ .....  SSSSC .....  SSSXS ...!.  SSSXX .....  SSSX_ .....  SSSXC .....
    SSS_S .....  SSS_X .....  SSS__ .....  SSS_C .....  SSSCS .....  SSSCX .....  SSSC_ .....  SSSCC .....
    SSXSS ..!..  SSXS_ ..!..  SSXSC ..!..  SSXXS .....  SSXXX .....  SSXX_ .....  SSXXC .....  SSX_S .....
    SSX_X .....  SSX__ .....  SSX_C .....  SSXCS .....  SSXCX .....  SSXC_ .....  SSXCC .....  SS_SS .....
    SS_SX .....  SS_S_ .....  SS_SC .....  SS_XS .....  SS_XX .....  SS_X_ .....  SS_XC .....  SS__S .....
    SS__X .....  SS___ .....  SS__C .....  SS_CS .....  SS_CX .....  SS_C_ .....  SS_CC .....  SSCSS .....
    SSCSX .....  SSCS_ .....  SSCSC .....  SSCXS .....  SSCXX .....  SSCX_ .....  SSCXC .....  SSC_S .....
    SSC_X .....  SSC__ .....  SSC_C .....  SSCCS .....  SSCCX .....  SSCC_ .....  SSCCC .....  SXSSS .!...
    SXSSX .!...  SXSS_ .!...  SXSSC .!...  SXS_S .!...  SXS_X .!...  SXS__ .!...  SXS_C .!...  SXSCS .!...
    SXSCX .!...  SXSC_ .!...  SXSCC .!...  SXXSS .....  SXXSX ...!.  SXXS_ .....  SXXSC .....  SXXXS .....
    SXXXX .....  SXXX_ .....  SXXXC .....  SXX_S .....  SXX_X .....  SXX__ .....  SXX_C .....  SXXCS .....
    SXXCX .....  SXXC_ .....  SXXCC .....  SX_SS .....  SX_SX .....  SX_S_ .....  SX_SC .....  SX_XS .....
    SX_XX .....  SX_X_ .....  SX_XC .....  SX__S .....  SX__X .....  SX___ .....  SX__C .....  SX_CS .....
    SX_CX .....  SX_C_ .....  SX_CC .....  SXCSS .....  SXCSX .....  SXCS_ .....  SXCSC .....  SXCXS .....
    SXCXX .....  SXCX_ .....  SXCXC .....  SXC_S .....  SXC_X .....  SXC__ .....  SXC_C .....  SXCCS .....
    SXCCX .....  SXCC_ .....  SXCCC .....  S_SSS .....  S_SSX .....  S_SS_ .....  S_SSC .....  S_SXS ...!.
    S_SXX .....  S_SX_ .....  S_SXC .....  S_S_S .....  S_S_X .....  S_S__ .....  S_S_C .....  S_SCS .....
    S_SCX .....  S_SC_ .....  S_SCC .....  S_XSS .....  S_XSX ...!.  S_XS_ .....  S_XSC .....  S_XXS .....
    S_XXX .....  S_XX_ .....  S_XXC .....  S_X_S .....  S_X_X .....  S_X__ .....  S_X_C .....  S_XCS .....
    S_XCX .....  S_XC_ .....  S_XCC .....  S__SS .....  S__SX .....  S__S_ .....  S__SC .....  S__XS .....
    S__XX .....  S__X_ .....  S__XC .....  S___S .....  S___X .....  S____ .....  S___C .....  S__CS .....
    S__CX .....  S__C_ .....  S__CC .....  S_CSS .....  S_CSX .....  S_CS_ .....  S_CSC .....  S_CXS .....
    S_CXX .....  S_CX_ .....  S_CXC .....  S_C_S .....  S_C_X .....  S_C__ .....  S_C_C .....  S_CCS .....
    S_CCX .....  S_CC_ .....  S_CCC .....  SCSSS .....  SCSSX .....  SCSS_ .....  SCSSC .....  SCSXS ...!.
    SCSXX .....  SCSX_ .....  SCSXC .....  SCS_S .....  SCS_X .....  SCS__ .....  SCS_C .....  SCSCS .....
    SCSCX .....  SCSC_ .....  SCSCC .....  SCXSS .....  SCXSX ...!.  SCXS_ .....  SCXSC .....  SCXXS .....
    SCXXX .....  SCXX_ .....  SCXXC .....  SCX_S .....  SCX_X .....  SCX__ .....  SCX_C .....  SCXCS .....
    SCXCX .....  SCXC_ .....  SCXCC .....  SC_SS .....  SC_SX .....  SC_S_ .....  SC_SC .....  SC_XS .....
    SC_XX .....  SC_X_ .....  SC_XC .....  SC__S .....  SC__X .....  SC___ .....  SC__C .....  SC_CS .....
    SC_CX .....  SC_C_ .....  SC_CC .....  SCCSS .....  SCCSX .....  SCCS_ .....  SCCSC .....  SCCXS .....
    SCCXX .....  SCCX_ .....  SCCXC .....  SCC_S .....  SCC_X .....  SCC__ .....  SCC_C .....  SCCCS .....
    SCCCX .....  SCCC_ .....  SCCCC .....  XSSSS .....  XSSSX .....  XSSS_ .....  XSSSC .....  XSSXS ...!.
    XSSXX .....  XSSX_ .....  XSSXC .....  XSS_S .....  XSS_X .....  XSS__ .....  XSS_C .....  XSSCS .....
    XSSCX .....  XSSC_ .....  XSSCC .....  XSXXS .!...  XSXXX .!...  XSXX_ .!...  XSXXC .!...  XSX_S .!...
    XSX_X .!...  XSX__ .!...  XSX_C .!...  XSXCS .!...  XSXCX .!...  XSXC_ .!...  XSXCC .!...  XS_SS .....
    XS_SX .....  XS_S_ .....  XS_SC .....  XS_XS .....  XS_XX .....  XS_X_ .....  XS_XC .....  XS__S .....
    XS__X .....  XS___ .....  XS__C .....  XS_CS .....  XS_CX .....  XS_C_ .....  XS_CC .....  XSCSS .....
    XSCSX .....  XSCS_ .....  XSCSC .....  XSCXS .....  XSCXX .....  XSCX_ .....  XSCXC .....  XSC_S .....
    XSC_X .....  XSC__ .....  XSC_C .....  XSCCS .....  XSCCX .....  XSCC_ .....  XSCCC .....  XXSSS .....
    XXSSX .....  XXSS_ .....  XXSSC .....  XXSXX ..!..  XXSX_ ..!..  XXSXC ..!..  XXS_S .....  XXS_X .....
    XXS__ .....  XXS_C .....  XXSCS .....  XXSCX .....  XXSC_ .....  XXSCC .....  XXXSS .....  XXXSX ...!.
    XXXS_ .....  XXXSC .....  XXXXS .....  XXXXX .....  XXXX_ .....  XXXXC .....  XXX_S .....  XXX_X .....
    XXX__ .....  XXX_C .....  XXXCS .....  XXXCX .....  XXXC_ .....  XXXCC .....  XX_SS .....  XX_SX .....
    XX_S_ .....  XX_SC .....  XX_XS .....  XX_XX .....  XX_X_ .....  XX_XC .....  XX__S .....  XX__X .....
    XX___ .....  XX__C .....  XX_CS .....  XX_CX .....  XX_C_ .....  XX_CC .....  XXCSS .....  XXCSX .....
    XXCS_ .....  XXCSC .....  XXCXS .....  XXCXX .....  XXCX_ .....  XXCXC .....  XXC_S .....  XXC_X .....
    XXC__ .....  XXC_C .....  XXCCS .....  XXCCX .....  XXCC_ .....  XXCCC .....  X_SSS .....  X_SSX .....
    X_SS_ .....  X_SSC .....  X_SXS ...!.  X_SXX .....  X_SX_ .....  X_SXC .....  X_S_S .....  X_S_X .....
    X_S__ .....  X_S_C .....  X_SCS .....  X_SCX .....  X_SC_ .....  X_SCC .....  X_XSS .....  X_XSX ...!.
    X_XS_ .....  X_XSC .....  X_XXS .....  X_XXX .....  X_XX_ .....  X_XXC .....  X_X_S .....  X_X_X .....
    X_X__ .....  X_X_C .....  X_XCS .....  X_XCX .....  X_XC_ .....  X_XCC .....  X__SS .....  X__SX .....
    X__S_ .....  X__SC .....  X__XS .....  X__XX .....  X__X_ .....  X__XC .....  X___S .....  X___X .....
    X____ .....  X___C .....  X__CS .....  X__CX .....  X__C_ .....  X__CC .....  X_CSS .....  X_CSX .....
    X_CS_ .....  X_CSC .....  X_CXS .....  X_CXX .....  X_CX_ .....  X_CXC .....  X_C_S .....  X_C_X .....
    X_C__ .....  X_C_C .....  X_CCS .....  X_CCX .....  X_CC_ .....  X_CCC .....  XCSSS .....  XCSSX .....
    XCSS_ .....  XCSSC .....  XCSXS ...!.  XCSXX .....  XCSX_ .....  XCSXC .....  XCS_S .....  XCS_X .....
    XCS__ .....  XCS_C .....  XCSCS .....  XCSCX .....  XCSC_ .....  XCSCC .....  XCXSS .....  XCXSX ...!.
    XCXS_ .....  XCXSC .....  XCXXS .....  XCXXX .....  XCXX_ .....  XCXXC .....  XCX_S .....  XCX_X .....
    XCX__ .....  XCX_C .....  XCXCS .....  XCXCX .....  XCXC_ .....  XCXCC .....  XC_SS .....  XC_SX .....
    XC_S_ .....  XC_SC .....  XC_XS .....  XC_XX .....  XC_X_ .....  XC_XC .....  XC__S .....  XC__X .....
    XC___ .....  XC__C .....  XC_CS .....  XC_CX .....  XC_C_ .....  XC_CC .....  XCCSS .....  XCCSX .....
    XCCS_ .....  XCCSC .....  XCCXS .....  XCCXX .....  XCCX_ .....  XCCXC .....  XCC_S .....  XCC_X .....
    XCC__ .....  XCC_C .....  XCCCS .....  XCCCX .....  XCCC_ .....  XCCCC .....  _SSSS .....  _SSSX .....
    _SSS_ .....  _SSSC .....  _SSXS ...!.  _SSXX .....  _SSX_ .....  _SSXC .....  _SS_S .....  _SS_X .....
    _SS__ .....  _SS_C .....  _SSCS .....  _SSCX .....  _SSC_ .....  _SSCC .....  _SXSS ..!..  _SXS_ ..!..
    _SXSC ..!..  _SXXS .....  _SXXX .....  _SXX_ .....  _SXXC .....  _SX_S .....  _SX_X .....  _SX__ .....
    _SX_C .....  _SXCS .....  _SXCX .....  _SXC_ .....  _SXCC .....  _S_SS .....  _S_SX .....  _S_S_ .....
    _S_SC .....  _S_XS .....  _S_XX .....  _S_X_ .....  _S_XC .....  _S__S .....  _S__X .....  _S___ .....
    _S__C .....  _S_CS .....  _S_CX .....  _S_C_ .....  _S_CC .....  _SCSS .....  _SCSX .....  _SCS_ .....
    _SCSC .....  _SCXS .....  _SCXX .....  _SCX_ .....  _SCXC .....  _SC_S .....  _SC_X .....  _SC__ .....
    _SC_C .....  _SCCS .....  _SCCX .....  _SCC_ .....  _SCCC .....  _XSSS .....  _XSSX .....  _XSS_ .....
    _XSSC .....  _XSXX ..!..  _XSX_ ..!..  _XSXC ..!..  _XS_S .....  _XS_X .....  _XS__ .....  _XS_C .....
    _XSCS .....  _XSCX .....  _XSC_ .....  _XSCC .....  _XXSS .....  _XXSX ...!.  _XXS_ .....  _XXSC .....
    _XXXS .....  _XXXX .....  _XXX_ .....  _XXXC .....  _XX_S .....  _XX_X .....  _XX__ .....  _XX_C .....
    _XXCS .....  _XXCX .....  _XXC_ .....  _XXCC .....  _X_SS .....  _X_SX .....  _X_S_ .....  _X_SC .....
    _X_XS .....  _X_XX .....  _X_X_ .....  _X_XC .....  _X__S .....  _X__X .....  _X___ .....  _X__C .....
    _X_CS .....  _X_CX .....  _X_C_ .....  _X_CC .....  _XCSS .....  _XCSX .....  _XCS_ .....  _XCSC .....
    _XCXS .....  _XCXX .....  _XCX_ .....  _XCXC .....  _XC_S .....  _XC_X .....  _XC__ .....  _XC_C .....
    _XCCS .....  _XCCX .....  _XCC_ .....  _XCCC .....  __SSS .....  __SSX .....  __SS_ .....  __SSC .....
    __SXS ...!.  __SXX .....  __SX_ .....  __SXC .....  __S_S .....  __S_X .....  __S__ .....  __S_C .....
    __SCS .....  __SCX .....  __SC_ .....  __SCC .....  __XSS .....  __XSX ...!.  __XS_ .....  __XSC .....
    __XXS .....  __XXX .....  __XX_ .....  __XXC .....  __X_S .....  __X_X .....  __X__ .....  __X_C .....
    __XCS .....  __XCX .....  __XC_ .....  __XCC .....  ___SS .....  ___SX .....  ___S_ .....  ___SC .....
    ___XS .....  ___XX .....  ___X_ .....  ___XC .....  ____S .....  ____X .....  _____ .....  ____C .....
    ___CS .....  ___CX .....  ___C_ .....  ___CC .....  __CSS .....  __CSX .....  __CS_ .....  __CSC .....
    __CXS .....  __CXX .....  __CX_ .....  __CXC .....  __C_S .....  __C_X .....  __C__ .....  __C_C .....
    __CCS .....  __CCX .....  __CC_ .....  __CCC .....  _CSSS .....  _CSSX .....  _CSS_ .....  _CSSC .....
    _CSXS ...!.  _CSXX .....  _CSX_ .....  _CSXC .....  _CS_S .....  _CS_X .....  _CS__ .....  _CS_C .....
    _CSCS .....  _CSCX .....  _CSC_ .....  _CSCC .....  _CXSS .....  _CXSX ...!.  _CXS_ .....  _CXSC .....
    _CXXS .....  _CXXX .....  _CXX_ .....  _CXXC .....  _CX_S .....  _CX_X .....  _CX__ .....  _CX_C .....
    _CXCS .....  _CXCX .....  _CXC_ .....  _CXCC .....  _C_SS .....  _C_SX .....  _C_S_ .....  _C_SC .....
    _C_XS .....  _C_XX .....  _C_X_ .....  _C_XC .....  _C__S .....  _C__X .....  _C___ .....  _C__C .....
    _C_CS .....  _C_CX .....  _C_C_ .....  _C_CC .....  _CCSS .....  _CCSX .....  _CCS_ .....  _CCSC .....
    _CCXS .....  _CCXX .....  _CCX_ .....  _CCXC .....  _CC_S .....  _CC_X .....  _CC__ .....  _CC_C .....
    _CCCS .....  _CCCX .....  _CCC_ .....  _CCCC .....  CSSSS .....  CSSSX .....  CSSS_ .....  CSSSC .....
    CSSXS ...!.  CSSXX .....  CSSX_ .....  CSSXC .....  CSS_S .....  CSS_X .....  CSS__ .....  CSS_C .....
    CSSCS .....  CSSCX .....  CSSC_ .....  CSSCC .....  CSXSS ..!..  CSXS_ ..!..  CSXSC ..!..  CSXXS .....
    CSXXX .....  CSXX_ .....  CSXXC .....  CSX_S .....  CSX_X .....  CSX__ .....  CSX_C .....  CSXCS .....
    CSXCX .....  CSXC_ .....  CSXCC .....  CS_SS .....  CS_SX .....  CS_S_ .....  CS_SC .....  CS_XS .....
    CS_XX .....  CS_X_ .....  CS_XC .....  CS__S .....  CS__X .....  CS___ .....  CS__C .....  CS_CS .....
    CS_CX .....  CS_C_ .....  CS_CC .....  CSCSS .....  CSCSX .....  CSCS_ .....  CSCSC .....  CSCXS .....
    CSCXX .....  CSCX_ .....  CSCXC .....  CSC_S .....  CSC_X .....  CSC__ .....  CSC_C .....  CSCCS .....
    CSCCX .....  CSCC_ .....  CSCCC .....  CXSSS .....  CXSSX .....  CXSS_ .....  CXSSC .....  CXSXX ..!..
    CXSX_ ..!..  CXSXC ..!..  CXS_S .....  CXS_X .....  CXS__ .....  CXS_C .....  CXSCS .....  CXSCX .....
    CXSC_ .....  CXSCC .....  CXXSS .....  CXXSX ...!.  CXXS_ .....  CXXSC .....  CXXXS .....  CXXXX .....
    CXXX_ .....  CXXXC .....  CXX_S .....  CXX_X .....  CXX__ .....  CXX_C .....  CXXCS .....  CXXCX .....
    CXXC_ .....  CXXCC .....  CX_SS .....  CX_SX .....  CX_S_ .....  CX_SC .....  CX_XS .....  CX_XX .....
    CX_X_ .....  CX_XC .....  CX__S .....  CX__X .....  CX___ .....  CX__C .....  CX_CS .....  CX_CX .....
    CX_C_ .....  CX_CC .....  CXCSS .....  CXCSX .....  CXCS_ .....  CXCSC .....  CXCXS .....  CXCXX .....
    CXCX_ .....  CXCXC .....  CXC_S .....  CXC_X .....  CXC__ .....  CXC_C .....  CXCCS .....  CXCCX .....
    CXCC_ .....  CXCCC .....  C_SSS .....  C_SSX .....  C_SS_ .....  C_SSC .....  C_SXS ...!.  C_SXX .....
    C_SX_ .....  C_SXC .....  C_S_S .....  C_S_X .....  C_S__ .....  C_S_C .....  C_SCS .....  C_SCX .....
    C_SC_ .....  C_SCC .....  C_XSS .....  C_XSX ...!.  C_XS_ .....  C_XSC .....  C_XXS .....  C_XXX .....
    C_XX_ .....  C_XXC .....  C_X_S .....  C_X_X .....  C_X__ .....  C_X_C .....  C_XCS .....  C_XCX .....
    C_XC_ .....  C_XCC .....  C__SS .....  C__SX .....  C__S_ .....  C__SC .....  C__XS .....  C__XX .....
    C__X_ .....  C__XC .....  C___S .....  C___X .....  C____ .....  C___C .....  C__CS .....  C__CX .....
    C__C_ .....  C__CC .....  C_CSS .....  C_CSX .....  C_CS_ .....  C_CSC .....  C_CXS .....  C_CXX .....
    C_CX_ .....  C_CXC .....  C_C_S .....  C_C_X .....  C_C__ .....  C_C_C .....  C_CCS .....  C_CCX .....
    C_CC_ .....  C_CCC .....  CCSSS .....  CCSSX .....  CCSS_ .....  CCSSC .....  CCSXS ...!.  CCSXX .....
    CCSX_ .....  CCSXC .....  CCS_S .....  CCS_X .....  CCS__ .....  CCS_C .....  CCSCS .....  CCSCX .....
    CCSC_ .....  CCSCC .....  CCXSS .....  CCXSX ...!.  CCXS_ .....  CCXSC .....  CCXXS .....  CCXXX .....
    CCXX_ .....  CCXXC .....  CCX_S .....  CCX_X .....  CCX__ .....  CCX_C .....  CCXCS .....  CCXCX .....
    CCXC_ .....  CCXCC .....  CC_SS .....  CC_SX .....  CC_S_ .....  CC_SC .....  CC_XS .....  CC_XX .....
    CC_X_ .....  CC_XC .....  CC__S .....  CC__X .....  CC___ .....  CC__C .....  CC_CS .....  CC_CX .....
    CC_C_ .....  CC_CC .....  CCCSS .....  CCCSX .....  CCCS_ .....  CCCSC .....  CCCXS .....  CCCXX .....
    CCCX_ .....  CCCXC .....  CCC_S .....  CCC_X .....  CCC__ .....  CCC_C .....  CCCCS .....  CCCCX .....
    CCCC_ .....  CCCCC .....
";
const PATTERNS_ACROSS: &str = "
    SSSSS .....  SSSSX .....  SSSS_ .....  SSSXS ...!.  SSSXX .....  SSSX_ .....  SSS_S .....  SSS_X .....
    SSS__ .....  SSXSS ..!..  SSXS_ ..!..  SSXXS .....  SSXXX .....  SSXX_ .....  SSX_S .....  SSX_X .....
    SSX__ .....  SS_SS .....  SS_SX .....  SS_S_ .....  SS_XS .....  SS_XX .....  SS_X_ .....  SS__S .....
    SS__X .....  SS___ .....  SXSSS .!...  SXSSX .!...  SXSS_ .!...  SXS_S .!...  SXS_X .!...  SXS__ .!...
    SXXSS .....  SXXSX ...!.  SXXS_ .....  SXXXS .....  SXXXX .....  SXXX_ .....  SXX_S .....  SXX_X .....
    SXX__ .....  SX_SS .....  SX_SX .....  SX_S_ .....  SX_XS .....  SX_XX .....  SX_X_ .....  SX__S .....
    SX__X .....  SX___ .....  S_SSS .....  S_SSX .....  S_SS_ .....  S_SXS ...!.  S_SXX .....  S_SX_ .....
    S_S_S .....  S_S_X .....  S_S__ .....  S_XSS .....  S_XSX ...!.  S_XS_ .....  S_XXS .....  S_XXX .....
    S_XX_ .....  S_X_S .....  S_X_X .....  S_X__ .....  S__SS .....  S__SX .....  S__S_ .....  S__XS .....
    S__XX .....  S__X_ .....  S___S .....  S___X .....  S____ .....  XSSSS .....  XSSSX .....  XSSS_ .....
    XSSXS ...!.  XSSXX .....  XSSX_ .....  XSS_S .....  XSS_X .....  XSS__ .....  XSXXS .!...  XSXXX .!...
    XSXX_ .!...  XSX_S .!...  XSX_X .!...  XSX__ .!...  XS_SS .....  XS_SX .....  XS_S_ .....  XS_XS .....
    XS_XX .....  XS_X_ .....  XS__S .....  XS__X .....  XS___ .....  XXSSS .....  XXSSX .....  XXSS_ .....
    XXSXX ..!..  XXSX_ ..!..  XXS_S .....  XXS_X .....  XXS__ .....  XXXSS .....  XXXSX ...!.  XXXS_ .....
    XXXXS .....  XXXXX .....  XXXX_ .....  XXX_S .....  XXX_X .....  XXX__ .....  XX_SS .....  XX_SX .....
    XX_S_ .....  XX_XS .....  XX_XX .....  XX_X_ .....  XX__S .....  XX__X .....  XX___ .....  X_SSS .....
    X_SSX .....  X_SS_ .....  X_SXS ...!.  X_SXX .....  X_SX_ .....  X_S_S .....  X_S_X .....  X_S__ .....
    X_XSS .....  X_XSX ...!.  X_XS_ .....  X_XXS .....  X_XXX .....  X_XX_ .....  X_X_S .....  X_X_X .....
    X_X__ .....  X__SS .....  X__SX .....  X__S_ .....  X__XS .....  X__XX .....  X__X_ .....  X___S .....
    X___X .....  X____ .....  _SSSS .....  _SSSX .....  _SSS_ .....  _SSXS ...!.  _SSXX .....  _SSX_ .....
    _SS_S .....  _SS_X .....  _SS__ .....  _SXSS ..!..  _SXS_ ..!..  _SXXS .....  _SXXX .....  _SXX_ .....
    _SX_S .....  _SX_X .....  _SX__ .....  _S_SS .....  _S_SX .....  _S_S_ .....  _S_XS .....  _S_XX .....
    _S_X_ .....  _S__S .....  _S__X .....  _S___ .....  _XSSS .....  _XSSX .....  _XSS_ .....  _XSXX ..!..
    _XSX_ ..!..  _XS_S .....  _XS_X .....  _XS__ .....  _XXSS .....  _XXSX ...!.  _XXS_ .....  _XXXS .....
    _XXXX .....  _XXX_ .....  _XX_S .....  _XX_X .....  _XX__ .....  _X_SS .....  _X_SX .....  _X_S_ .....
    _X_XS .....  _X_XX .....  _X_X_ .....  _X__S .....  _X__X .....  _X___ .....  __SSS .....  __SSX .....
    __SS_ .....  __SXS ...!.  __SXX .....  __SX_ .....  __S_S .....  __S_X .....  __S__ .....  __XSS .....
    __XSX ...!.  __XS_ .....  __XXS .....  __XXX .....  __XX_ .....  __X_S .....  __X_X .....  __X__ .....
    ___SS .....  ___SX .....  ___S_ .....  ___XS .....  ___XX .....  ___X_ .....  ____S .....  ____X .....
    _____ .....
";

#[test]
fn marks_a_formula_between_two_equal_ones() {
    assert_marks(INCONSISTENT, Warning::InconsistentFormula);

    for (patterns, is_down) in [(PATTERNS_DOWN, true), (PATTERNS_ACROSS, false)] {
        let words: Vec<_> = patterns.split_whitespace().collect();
        for pair in words.chunks(2) {
            assert_eq!(
                pattern_marks(pair[0], is_down),
                pair[1],
                "{}, down: {is_down}",
                pair[0]
            );
        }
    }
}

fn pattern_marks(pattern: &str, is_down: bool) -> String {
    let addresses: Vec<_> = (0..pattern.len())
        .map(|index| {
            if is_down {
                format!("B{}", index + 1)
            } else {
                format!("{}2", &"ABCDE"[index..=index])
            }
        })
        .collect();
    let cells: Vec<_> = pattern
        .chars()
        .zip(&addresses)
        .filter_map(|(kind, address)| {
            let read = if is_down {
                address.replace('B', "A")
            } else {
                address.replace('2', "$1")
            };
            match kind {
                'S' => Some(format!("{address}: ={read}*2")),
                'X' => Some(format!("{address}: ={read}*3")),
                'C' => Some(format!("{address}: 7")),
                _ => None,
            }
        })
        .collect();

    let description = cells.join(" | ");
    let found = if cells.is_empty() {
        Vec::new()
    } else {
        marked(&description, Warning::InconsistentFormula)
    };
    addresses
        .iter()
        .map(|address| {
            if found.contains(&address.as_str()) {
                '!'
            } else {
                '.'
            }
        })
        .collect()
}

const GRID: &str = "A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | B1: 10 | B2: 20 | B3: 30 | B4: 40 | B5: 50 | B6: 60 | C1: 100 | C2: 200 | C3: 300 | C4: 400 | C5: 500 | C6: 600 | D1: 1 | D2: 2 | D3: 3 | D4: 4 | D5: 5 | D6: 6";

/// Formulas in E9 beside the numbers of [`GRID`].
const OMITS_CELLS: &[&str] = &[
    "=SUM(A2:A4,5)",
    "=SUM(A2:A4,B2:B4)",
    "=SUM(A2:A4,B1:B6)",
    "=SUM(A2:A4,C1)",
    "=SUM(A2:A4,)",
    "=ROUND(SUM(A2:A4),2)",
    "=IF(SUM(A2:A4)>1,1,2)",
    "=SUM(A2:A4)+SUM(B2:B4)",
    "=SUM(A1:A6)+SUM(B2:B4)",
    "=SUM(B2:B4)+SUM(A1:A6)",
    "=SUM(A2:A4)/COUNT(A2:A4)",
    "=SUM($A2:$A4)",
    "=SUM($A$2:A4)",
    "=SUM(A2:$A$4)",
    "=SUM(A$2:A4)",
    "=SUM(A4:A2)",
    "=PRODUCT(A2:A4)",
    "=SUMPRODUCT(A2:A4,B2:B4)",
    "=ROWS(A2:A4)",
    "=SUM(A2:A4*2)",
    "=SUM(OFFSET(A2:A4,0,0))",
    "=SUM((A2:A4,B2:B3))",
    "=LAMBDA(x,SUM(x))(A2:A4)",
    "=LET(x,A2:A4,SUM(x))",
    "=INDEX(FILTER(A2:A4,A2:A4>2),1)",
    "=SUM(A2:B2)",
    "=SUM(B2:C2)",
    "=SUM(A1:B1)",
    "=XLOOKUP(2,A2:A4,B2:B4)",
    "=MATCH(3,A2:A4,0)",
    "=TEXTJOIN(\",\",TRUE,A2:A4)",
    "=@A2:A4",
    "=MEDIAN(A2:A4)",
    "=SUBTOTAL(109,A2:A4)",
    "=SUM(A2:A4)%",
    "=SUMIFS(B2:B4,A2:A4,\">1\")",
    "=SUMIFS(B2:B4,A1:A3,\">1\")",
    "=AVERAGEIF(A2:A4,\">1\",B2:B4)",
    "=AVERAGEIFS(B2:B4,A2:A4,\">1\")",
    "=COUNTIFS(A2:A4,\">1\")",
    "=COUNTIFS(A2:A4,\">1\",B2:B4,\">1\")",
    "=MAXIFS(B2:B4,A2:A4,\">1\")",
    "=COUNTIF(A2:A4,\">1\")",
    "=INDEX(B2:B4,MATCH(2,A2:A4,0))",
    "=CORREL(A2:A4,B2:B4)",
    "=SUM(A2:A4)+A20",
    "=SUM(A2:A4,A20:A22)",
    "=SUM(A2:A4)/A3",
    "=SUM(A2:A4)+SUM(A3:B3)",
    "=IFERROR(SUM(A2:A4),0)",
    "=SUM(IF(TRUE,A2:A4))",
    "=SUM(TRANSPOSE(A2:A4))",
    "=SUM(SORT(A2:A4))",
];

const OMITS_NONE: &[&str] = &[
    "=SUM(A2:A3,A5:A6)",
    "=SUM(A1:A3,A5:A6)",
    "=SUM(A1:A5,A6)",
    "=SUM(A1:A5)+A6",
    "=SUM(A2:A5)+A6",
    "=SUM(A$2:A$4)",
    "=SUMIF(A2:A4,\">1\",B2:B4)",
    "=SORT(A2:A4)",
    "=SUM(A2:B4)",
    "=SUMIF(A2:A4,\">1\")",
    "=SUMIF(A2:A4,\">1\",B1:B6)",
    "=SUMIF(A1:A6,\">1\",B2:B4)",
    "=SUMIF(A1:A6,\">1\",B1:B3)",
    "=LOOKUP(2,A2:A4,B2:B4)",
    "=SUMIF(A2:A4,\">1\",B2:B4)*2",
    "=SUMIF(A2:A4,\">1\",B2:B4)+SUM(D2:D4)",
    "=SUM(SUMIF(A2:A4,\">1\",B2:B4),D2:D4)",
    "=SUM(A2:A4)+SUM(A3:A5)",
    "=SUM(A2:A5)-SUM(A3:A4)",
    "=SUM(A2:A4)+SUM(A1:B6)",
    "=SUM(A2:A4)/SUM(A:A)",
    "=SUM(A2:B2)+D2",
    "=SUM(A2:A4)/$A$6",
    "=SUM(A2:A4)+S2!A1",
    "=CHOOSE(1,A2:A4)",
    "=A2:A4",
    "=TRANSPOSE(A2:A4)",
    "=UNIQUE(A2:A4)",
    "=FREQUENCY(A2:A4,B2:B4)",
];

const OMITTED_CELLS: &[Case] = &[
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A3:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A1:A4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A1:A3)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A3)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | C1: =SUM(A2:A4)", "C1"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | C1: =SUM(A1:A3)", "C1"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | H11: =SUM(A2:A4)", "H11"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | S2!A1: =SUM(Sheet1!A2:A4)", "S2!A1"),
    ("A1: 'x | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", ""),
    ("A1: 1 | A2: 'x | A3: 3 | A4: 4 | A5: =SUM(A3:A4)", ""),
    ("A1: 1 | A3: 3 | A4: 4 | A5: =SUM(A3:A4)", ""),
    ("A1: 2024 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", "A5"),
    ("A1: TRUE | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", ""),
    ("A1: 45293 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", "A5"),
    ("A1: =NA() | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", ""),
    ("A1: =1+1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", ""),
    ("A1: '5 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: =SUM(A3:A3)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: =SUM(A3)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: =A3", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A3,A4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A1:A2,A3:A4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =AVERAGE(A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =COUNT(A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =MAX(A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =COUNTIF(A2:A4,\">1\")", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | C5: =VLOOKUP(2,A2:A4,1,FALSE)", "C5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | C5: =INDEX(A2:A4,1)", "C5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM(A2:A4)*2", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUM($A$2:$A$4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUBTOTAL(9,A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: =SUMPRODUCT(A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | C1: =A2:A4*2", ""),
    ("A1: 1 | B1: 2 | C1: 3 | D1: 4 | E1: =SUM(B1:D1)", "E1"),
    ("A1: 1 | B1: 2 | C1: 3 | D1: 4 | E1: =SUM(A1:C1)", "E1"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | B1: 1 | B2: 2 | B3: 3 | B4: 4 | C1: 1 | C2: 2 | C3: 3 | C4: 4 | E1: =SUM(A2:C4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | B1: 1 | B2: 2 | B3: 3 | B4: 4 | C1: 1 | C2: 2 | C3: 3 | C4: 4 | E1: =SUM(B1:C4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | B1: 1 | B2: 2 | B3: 3 | B4: 4 | C1: 1 | C2: 2 | C3: 3 | C4: 4 | B5: =SUM(B1:B4)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | B1: 1 | B2: 2 | B3: 3 | B4: 4 | C1: 1 | C2: 2 | C3: 3 | C4: 4 | B5: =SUM(B2:B4)", "B5"),
    ("A1: 1 | A2: 2 | C1: =SUM(A:A)", ""),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: 7 | A8: 8 | A9: =SUM(A6:A8)", "A9"),
    ("A1: 1 | A2: 2 | A4: 4 | A3: =SUM(A1:A2)", ""),
    ("A1: 1 | A2: 2 | A4: 4 | A5: =SUM(A2:A4)", "A5"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: =SUM(A2:A3)", "A4"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | B1: =SUM(A2:A4)", "B1"),
    ("A1: 1 | A3: 3 | A4: 4 | A5: 5 | E9: =SUM(A3:A4)", "E9"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A7: =SUM(A1:A5)", "A7"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: 4 | A5: 5 | A6: 6 | A9: =SUM(A1:A5)", "A9"),
    ("A1: 1 | A2: 2 | A3: 3 | A4: =1+1 | E9: =SUM(A2:A3)", "E9"),
    ("A1: 'x | A2: 2 | A3: 3 | A4: 4 | E9: =SUM(A2:A3)", "E9"),
    ("A1: 1 | A2: =1 | A3: =2 | E9: =SUM(A2:A3)", ""),
    ("A1: 1 | E9: =SUM(A2:A3)", "E9"),
    ("A1: 1 | A2: 'a | A3: 'b | E9: =SUM(A2:A3)", ""),
    ("A1: 1 | A2: 'a | A3: 3 | E9: =SUM(A2:A3)", ""),
    ("A1: 1 | A3: 3 | E9: =SUM(A2:A3)", "E9"),
    ("A1: 0 | A2: 2 | A3: 3 | E9: =SUM(A2:A3)", "E9"),
];

#[test]
fn marks_a_range_with_numbers_beside_it() {
    assert_marks(OMITTED_CELLS, Warning::OmittedCells);

    let is_marked = |formula: &&&str| {
        let cells = format!("{GRID} | S2!A1: 3 | E9: {formula}");
        !marked(&cells, Warning::OmittedCells).is_empty()
    };
    let missed: Vec<_> = OMITS_CELLS
        .iter()
        .filter(|formula| !is_marked(formula))
        .collect();
    let wrong: Vec<_> = OMITS_NONE.iter().filter(is_marked).collect();
    assert!(
        missed.is_empty() && wrong.is_empty(),
        "missed {missed:#?}, wrong {wrong:#?}"
    );
}

const EMPTY_REFERENCES: &[Case] = &[
    ("A1: 1 | A3: 3 | B5: ' | D1: =A1 | D2: =A2 | D3: =A1+A2 | D4: =SUM(A1:A3) | D5: =SUM(A5:A7) | D6: =ISBLANK(A2) | D7: =IF(TRUE,1,A2) | D8: =B5 | D9: =A2&\"x\" | D10: =COUNTA(A2) | D11: =S2!A1 | E1: =ROW(A2) | E2: =OFFSET(A1,1,0) | E3: =INDIRECT(\"A2\") | E4: =A1:A3 | E5: =A1:A1+A2 | E6: =VLOOKUP(1,A1:B3,2,FALSE) | E7: =SUM(A2,A1)", "E1 D2 D3 D4 E4 D5 E5 D6 E6 D7 E7 D9 D10 D11"),
];

#[test]
fn marks_references_to_blank_cells() {
    assert_marks(EMPTY_REFERENCES, Warning::EmptyReference);
}
