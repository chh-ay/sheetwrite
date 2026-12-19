import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";

import { CLOSE_ULPS, ulpDistance } from "./compare.js";
import { authoredAssertions, DOCUMENTED_EXAMPLES } from "./formula-evidence.js";
import { canonicalJson, sha256 } from "./normalize.js";
import type {
  ConformanceCase,
  ConformanceCorpus,
  ConformanceManifest,
  ConformanceResult,
  FormulaInventory,
  FormulaInventoryFunction,
  FormulaInventoryOperator,
  FormulaSubject,
  SemanticCategory,
} from "./types.js";

/** The corpus path recorded in the manifest; the corpus is generated, not read from it. */
export const CORPUS_PATH = "test/conformance/corpus.json";
export const INVENTORY_PATH = "test/conformance/formula-contract.inventory.json";
export const MAX_CORPUS_BYTES = 6 * 1024 * 1024;
export const REQUIRED_COUNTS = { formula: 5000, mutation: 250, workbook: 100 } as const;
export const REQUIRED_CATEGORIES: readonly SemanticCategory[] = [
  "normal",
  "empty",
  "mixed",
  "error",
  "boundary",
  "range-array",
  "mutation",
];

export const MUTATION_FEATURES = [
  "edit-precedent",
  "fill-formula",
  "copy-formula",
  "insert-row",
  "delete-row",
  "insert-column",
  "delete-column",
  "rename-sheet",
  "rename-name",
  "spill-obstruction-resize",
  "undo-redo",
  "recalculate",
] as const;

export const WORKBOOK_FEATURES = [
  "sheets",
  "names",
  "visibility",
  "tables",
  "hyperlinks",
  "conditional-formats",
  "styles",
  "merges",
  "panes",
  "validation",
  "notes",
  "formulas",
  "errors",
  "warnings",
] as const;

export const FEATURE_MINIMUM = 10;

const FORMULA_CATEGORIES = REQUIRED_CATEGORIES.filter(
  (category): category is Exclude<SemanticCategory, "mutation"> => category !== "mutation",
);
const SPEC_LICENSE = "Spec metadata; MIT";
const ORIGINAL_LICENSE = "Original; MIT";
const OPENFORMULA_URL =
  "https://docs.oasis-open.org/office/OpenDocument/v1.3/os/part4-formula/OpenDocument-v1.3-os-part4-formula.html";
const ECMA_376_URL =
  "https://ecma-international.org/publications-and-standards/standards/ecma-376/";

type CaseSource = ConformanceCase["source"];
type CaseWithoutChecksum = ConformanceCase;
type FormulaInputs = NonNullable<ConformanceCase["inputs"]>;

const BASE_INPUTS: FormulaInputs = [
  { cell: "A1", value: -100 },
  { cell: "A2", value: 60 },
  { cell: "A3", value: 60 },
  { cell: "B1", value: 1 },
  { cell: "B2", value: 2 },
  { cell: "B3", value: 3 },
];
// A probe that reads a base cell receives the base inputs.
const BASE_INPUT_REFERENCE = /[AB][1-3](?::[AB][1-3])?/;

const ARGUMENTS_BY_SIGNATURE: Record<string, string> = {
  address: "1,2",
  "array-unary": "A1:B2",
  "binary-number": "4,2",
  "cell-info": '"row",A1',
  choose: '2,"a","b"',
  "choose-axis": "A1:B3,1",
  "criteria-many": 'A1:A3,">1"',
  "criteria-one": 'A1:A3,">1"',
  "date-offset": "DATE(2020,1,15),1",
  "date-pair": "DATE(2020,1,2),DATE(2020,1,1)",
  "date-three": "2020,1,2",
  "euro-convert": '1000,"DEM","EUR"',
  filter: "A1:A3,B1:B3>2",
  "filter-xml": '"<r><a>1</a></r>","//a"',
  "find-search": '"a","cat"',
  hyperlink: '"https://example.com","Docs"',
  if: "TRUE,1,0",
  "if-error": "1,0",
  ifs: "TRUE,1",
  index: "A1:B3,1,1",
  indirect: '"A1"',
  irr: "A1:A3",
  "left-right": '"abc",1',
  let: "x,1,x",
  log: "8,2",
  "logical-variadic": "TRUE,FALSE",
  match: "60,A1:A3,0",
  mid: '"abc",2,1',
  networkdays: "DATE(2020,1,1),DATE(2020,1,3)",
  npv: "0.1,A1:A3",
  "number-value": '"1.5",".",","',
  offset: "A1,1,1",
  "optional-reference": "A1",
  "optional-variadic-values": "1,2,3",
  "pair-arrays": "A1:A3,B1:B3",
  "trim-range": "A1:B3",
  "vector-lookup": "60,A1:A3,B1:B3",
  "info-type": '"numfile"',
  "sheet-value": "A1",
  "sheets-reference": "A1",
  "point-angle": "1,1",
  "precise-rounding": "4.3,2",
  "radix-number": '"FF",16',
  "radix-text": "7,2",
  roman: "499,0",
  "roman-text": '"LVII"',
  percentile: "A1:A3,0.5",
  "period-payment": "0.1,1,10,1000",
  "pv-fv-pmt": "0.1,10,-100",
  "random-array": "2,2",
  "random-between": "1,6",
  rank: "60,A1:A3,0",
  rate: "1,0,-100,110",
  "repeat-text": '"a",2',
  replace: '"abc",2,1,"x"',
  "required-reference": "A1",
  round: "1.25,1",
  sequence: "2,2",
  sort: "A1:A3",
  substitute: '"aba","a","x"',
  subtotal: "9,A1:A3",
  sumif: 'A1:A3,">1",B1:B3',
  sumifs: 'B1:B3,A1:A3,">1"',
  switch: '2,1,"a",2,"b","c"',
  "table-lookup": "-100,A1:B3,2,FALSE",
  "take-drop": "A1:B3,1",
  "text-format": '1,"0"',
  "text-join": '",",TRUE,"a","b"',
  trunc: "1.25,1",
  "unary-number": "1",
  "unary-value": "1",
  unique: "A1:A3",
  "value-k": "A1:A3,1",
  "variadic-values": "1,2,2,4",
  "weekday-weeknum": "DATE(2020,1,1)",
  workday: "DATE(2020,1,1),1",
  xlookup: "60,A1:A3,B1:B3",
  xmatch: "60,A1:A3,0",
  "yearfrac-days360": "DATE(2020,1,1),DATE(2020,7,1)",
  zero: "",
};

const ARGUMENTS_BY_FUNCTION: Record<string, string> = {
  ACOTH: "2",
  ATANH: "0.5",
  COUNTBLANK: "A1:A3",
  "ERROR.TYPE": "1/0",
  DATEVALUE: '"2020-01-01"',
  TIMEVALUE: '"12:00"',
  "QUARTILE.INC": "B1:B3,2",
  "FORECAST.ETS": "14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}",
  "FORECAST.ETS.CONFINT": "14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}",
  "FORECAST.ETS.SEASONALITY": "{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}",
  "FORECAST.ETS.STAT": "{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},3",
};

const OPERATOR_ASSERTIONS: Readonly<Record<string, readonly [string, string]>> = {
  add: ["1+2=3", "2+3=5"],
  subtract: ["5-2=3", "9-4=5"],
  multiply: ["3*4=12", "5*6=30"],
  divide: ["8/2=4", "15/3=5"],
  power: ["2^3=8", "3^2=9"],
  concatenate: ['"a"&"b"="ab"', '"x"&2="x2"'],
  equal: ["2=2", '"a"="a"'],
  "not-equal": ["2<>3", '"a"<>"b"'],
  "less-than": ["2<3", '"a"<"b"'],
  "less-than-or-equal": ["2<=2", "2<=3"],
  "greater-than": ["3>2", '"b">"a"'],
  "greater-than-or-equal": ["3>=3", "3>=2"],
  percent: ["50%=0.5", "25%=0.25"],
  "unary-plus": ["+2=2", "+7=7"],
  "unary-minus": ["-2=-2", "-7=-7"],
  intersection: ["SUM(A1:B2 B1:B3)=3", "A1:B3 A2=60"],
  union: ["SUM((A1:A2,B1))=-39", "COUNT((A1,B2,B3))=3"],
};

// The generic operator probe writes `C1<token>1`, which a reference operator
// rejects because 1 is not a reference. These operators state each category
// with reference operands instead.
const CATEGORY_ASSERTIONS_BY_OPERATOR: Readonly<
  Record<string, Partial<Record<Exclude<SemanticCategory, "mutation" | "normal">, string>>>
> = {
  intersection: {
    empty: "AND(ISBLANK(C1:D1 C1),SUM(C1:D2 C1:C2)=0)",
    mixed: 'AND(COUNTA(C1:D1 C1:C2)=1,SUM(C1:D1 C1:C2)=0,C1:D1 C1="2")',
    error: "AND(ISERR(C1:C2 D1:D2),ISERROR(SUM(C1:C2 D1:D2)),ISERROR(C1:C2 OFFSET(C1,1/0,0)))",
    boundary: "AND(C1:XFD1 C1:C1048576=0,ROWS(C1:C1048576 A1:XFD1)=1)",
    "range-array": "AND(SUM(C1:C2 C1:D2)=3,ROWS(C1:C2 C1:D9)=2)",
  },
  concatenate: { boundary: 'AND(C1&"b"="0b",LEN(REPT("a",32767)&"b")=32767)' },
  // Unary plus returns its operand unchanged: text stays text (Excel 16.0.20625).
  "unary-plus": {
    mixed: 'AND(ISTEXT(+C1),+C1="2")',
  },
  union: {
    empty: "AND(COUNT((C1,C2))=0,SUM((C1,C2))=0)",
    mixed: "AND(SUM((C1,C2))=0,COUNTA((C1,C2))=1)",
    // OFFSET returns a reference, so Excel accepts this union at entry; it
    // refuses `(C1,1/0)`, a value beside the comma.
    error:
      "AND(ISERROR(SUM((C1,OFFSET(C1,1/0,0)))),ISERROR((C1,C2)),ISERROR(INDEX((C1,C2),1,1,3)))",
    boundary: "AND(AREAS((C1,C1))=2,INDEX((D1,C1),1,1,2)=0,SUM((C1,C1))=0)",
    "range-array": "AND(SUM((C1:C2,C1))=4,AREAS((C1:C2,C1:C2))=2)",
  },
};

const CATEGORY_ASSERTIONS_BY_FUNCTION: Readonly<
  Record<string, Partial<Record<Exclude<SemanticCategory, "mutation" | "normal">, string>>>
> = {
  ABS: {
    empty: "ABS(C1)=0",
    mixed: "ABS(C1)=2",
    // A range makes ABS an array, and TYPE of an array is 64 (Excel 16.0.20625).
    "range-array": "TYPE(ABS(C1:C2))=64",
    error: "ISERROR(ABS(1/0))",
    boundary: "ABS(C1)=0",
  },
  // AND, OR and XOR skip text and empty cells in a reference, and with no
  // logical value left they are #VALUE! (ERROR.TYPE 3), as their pages say.
  AND: {
    empty: "AND(AND(C1,TRUE),ERROR.TYPE(AND(C1))=3)",
    mixed: "AND(AND(C1,TRUE),ERROR.TYPE(AND(C1))=3)",
  },
  OR: {
    empty: "AND(NOT(OR(C1,FALSE)),ERROR.TYPE(OR(C1))=3)",
    mixed: "AND(NOT(OR(C1,FALSE)),ERROR.TYPE(OR(C1))=3)",
  },
  XOR: {
    empty: "AND(XOR(C1,TRUE),ERROR.TYPE(XOR(C1))=3)",
    mixed: "AND(XOR(C1,TRUE),ERROR.TYPE(XOR(C1))=3)",
  },
  // The NUMBERVALUE page gives 0 for empty text; VALUE and TEXT read an empty
  // cell as 0, and WEEKNUM puts serial 0 in week 0 (docs/contributing/excel-checks/coercion.md).
  VALUE: { empty: "VALUE(C1)=0" },
  TEXT: { empty: 'TEXT(C1,"0")="0"' },
  WEEKNUM: { empty: "WEEKNUM(C1)=0", boundary: "WEEKNUM(C1)=0" },
  // An empty cell is 0 to a number argument, while empty text is #VALUE!
  // (see VALUE above), so these read C1 as 0 and not as "".
  DOLLAR: { empty: "DOLLAR(C1,2)=DOLLAR(0,2)" },
  FIXED: { empty: "FIXED(C1,1)=FIXED(0,1)" },
  BAHTTEXT: { empty: "BAHTTEXT(C1)=BAHTTEXT(0)" },
  // ADDRESS takes values only, so a range gives one address per cell.
  ADDRESS: {
    "range-array": 'AND(ROWS(ADDRESS(C1:C2,2))=2,INDEX(ADDRESS(C1:C2,2),2)="$B$2")',
  },
  LET: {
    empty: "LET(x,C1,N(x))=0",
    mixed: 'LET(x,C1,T(x))="2"',
    error: "ISERROR(LET(x,1/0,x))",
    boundary: "LET(x,C1,x)=0",
    "range-array": "LET(x,SUM(C1:C2),x)=3",
  },
  IFERROR: { error: "IFERROR(1/0,0)=0" },
  ISERROR: { error: "ISERROR(1/0)=TRUE" },
  ISERR: { error: "ISERR(1/0)=TRUE" },
  ISNA: { error: "ISNA(1/0)=FALSE" },
  // Text past 255 UTF-16 units is long text to TYPE, ERROR.TYPE, N, T and
  // REPT's text; past 32,767 units REPT, SUBSTITUTE and REPLACE are #VALUE!,
  // CONCAT and TEXTJOIN #CALC!, and & and CONCATENATE cut it (Excel 16.0.20625).
  TYPE: {
    error: "TYPE(1/0)=16",
    boundary: 'AND(TYPE(C1)=1,TYPE(REPT("a",255))=2,TYPE(REPT("a",256))=64)',
  },
  REPT: {
    boundary:
      'AND(REPT(C1,2)="00",ERROR.TYPE(REPT("ab",20000))=3,LEN(REPT("a",32767))=32767,ISERROR(REPT(REPT("a",256),1)))',
  },
  SUBSTITUTE: {
    boundary: 'AND(SUBSTITUTE(C1,"0","x")="x",ERROR.TYPE(SUBSTITUTE(REPT("a",20000),"a","bb"))=3)',
  },
  REPLACE: {
    boundary: 'AND(REPLACE(C1,1,1,"x")="x",ERROR.TYPE(REPLACE(REPT("a",32767),1,0,"b"))=3)',
  },
  CONCAT: { boundary: 'AND(CONCAT(C1,"b")="0b",ERROR.TYPE(CONCAT(REPT("a",32767),"b"))=14)' },
  TEXTJOIN: {
    boundary:
      'AND(TEXTJOIN(",",TRUE,C1,"b")="0,b",ERROR.TYPE(TEXTJOIN(",",TRUE,REPT("a",32767),"b"))=14)',
  },
  CONCATENATE: { boundary: 'LEN(CONCATENATE(REPT("a",32767),"b"))=32767' },
  ISBLANK: { empty: "ISBLANK(C1)", error: "NOT(ISBLANK(1/0))" },
  ISNUMBER: { empty: "NOT(ISNUMBER(C1))", error: "NOT(ISNUMBER(1/0))" },
  ISTEXT: { error: "NOT(ISTEXT(1/0))" },
  ISLOGICAL: { error: "NOT(ISLOGICAL(1/0))" },
  TRIMRANGE: {
    empty: "ISERROR(TRIMRANGE(C1))",
    mixed: 'TRIMRANGE(C1)="2"',
    boundary: "TRIMRANGE(C1)=0",
  },
  // The halving of LOOKUP compares the text "2" with no number, so it finds
  // nothing.
  LOOKUP: {
    mixed: "ISNA(LOOKUP(C1,A1:A3,B1:B3))",
    "range-array": "ISERROR(LOOKUP(C1:C2,A1:A3,B1:B3))=ISERROR(VLOOKUP(C1:C2,A1:B3,2))",
    boundary: 'AND(LOOKUP(C1,{0,1})=0,ERROR.TYPE(LOOKUP(REPT("a",256),{"a"}))=3)',
  },
  "ERROR.TYPE": {
    error: "ERROR.TYPE(1/0)=2",
    empty: "ISNA(ERROR.TYPE(C1))",
    mixed: "ISNA(ERROR.TYPE(C1))",
    boundary: "ISNA(ERROR.TYPE(C1))",
    "range-array": "ISNUMBER(ERROR.TYPE(C1:C2))+ISNA(ERROR.TYPE(C1:C2))=1",
  },
  INFO: {
    empty: "ISERROR(INFO(C1))",
    mixed: "ISERROR(INFO(C1))",
    boundary: "ISERROR(INFO(C1))",
    "range-array": "ISERROR(INFO(C1:C2))",
  },
  ISNONTEXT: { error: "ISNONTEXT(1/0)" },
  ISREF: {
    empty: "ISREF(C1)",
    mixed: "ISREF(C1)",
    boundary: "ISREF(C1)",
    error: "NOT(ISREF(1/0))",
  },
  SHEET: { empty: "SHEET(C1)=1", mixed: "SHEET(C1)=1", boundary: "SHEET(C1)=1" },
  SHEETS: { empty: "SHEETS(C1)=1", mixed: "SHEETS(C1)=1", boundary: "SHEETS(C1)=1" },
  // A function that takes one value runs once for each cell of a range:
  // ACOS(1) is 0 and ACOS(2) is #NUM!, each in its own element.
  ACOS: {
    mixed: "ISERROR(ACOS(C1))",
    "range-array": "AND(INDEX(ACOS(C1:C2),1)=0,ISERROR(INDEX(ACOS(C1:C2),2)))",
  },
  ASIN: {
    mixed: "ISERROR(ASIN(C1))",
    "range-array": "AND(ISNUMBER(INDEX(ASIN(C1:C2),1)),ISERROR(INDEX(ASIN(C1:C2),2)))",
  },
  ACOSH: { empty: "ISERROR(ACOSH(C1))", boundary: "ISERROR(ACOSH(C1))" },
  ATANH: { mixed: "ISERROR(ATANH(C1))", "range-array": "ISERROR(ATANH(C1:C2))" },
  ACOTH: {
    empty: "ISERROR(ACOTH(C1))",
    boundary: "ISERROR(ACOTH(C1))",
    "range-array": "AND(ISERROR(INDEX(ACOTH(C1:C2),1)),ISNUMBER(INDEX(ACOTH(C1:C2),2)))",
  },
  COT: { empty: "ISERROR(COT(C1))", boundary: "ISERROR(COT(C1))" },
  CSC: { empty: "ISERROR(CSC(C1))", boundary: "ISERROR(CSC(C1))" },
  COTH: { empty: "ISERROR(COTH(C1))", boundary: "ISERROR(COTH(C1))" },
  CSCH: { empty: "ISERROR(CSCH(C1))", boundary: "ISERROR(CSCH(C1))" },
  ARABIC: {
    empty: "ARABIC(C1)=0",
    boundary: "ISERROR(ARABIC(C1))",
    mixed: "ISERROR(ARABIC(C1))",
    "range-array": "ISERROR(ARABIC(C1:C2))",
  },
  // The COUNT page: error values are not counted. The COUNTA page: they are.
  COUNT: { error: "COUNT(1/0,2,3)=2" },
  COUNTA: { mixed: "COUNTA(C1,2,3)=3", error: "COUNTA(1/0,2,3)=3" },
  // COUNTBLANK(0) is refused at entry, so the boundary states the count.
  COUNTBLANK: {
    empty: "COUNTBLANK(C1)=1",
    mixed: "COUNTBLANK(C1)=0",
    boundary: "COUNTBLANK(C1)=0",
  },
  // The SUMPRODUCT page: a non-numeric entry, such as the text in C1, is 0.
  // An empty cell given alone is #VALUE! (verified in Excel 16.0.20625).
  SUMPRODUCT: { empty: "ISERROR(SUMPRODUCT(C1,2,2,4))", mixed: "SUMPRODUCT(C1,2,2,4)=0" },
  SUBTOTAL: { mixed: "SUBTOTAL(C1,A1:A3)=3" },
  // Text in the data reference is skipped, so the array is empty: #NUM!
  // (ERROR.TYPE 6), as each page gives for an empty array.
  MEDIAN: { mixed: "ERROR.TYPE(MEDIAN(C1))=6" },
  LARGE: { mixed: "ERROR.TYPE(LARGE(C1,1))=6" },
  SMALL: { mixed: "ERROR.TYPE(SMALL(C1,1))=6" },
  "PERCENTILE.INC": { mixed: "ERROR.TYPE(PERCENTILE.INC(C1,0.5))=6" },
  "QUARTILE.INC": { mixed: "ERROR.TYPE(QUARTILE.INC(C1,2))=6" },
  // A criterion, or the lookup value of MATCH, LOOKUP, VLOOKUP and HLOOKUP,
  // past 255 UTF-16 units is #VALUE!, as is SEARCH's text to find; FIND,
  // XLOOKUP and XMATCH take longer text. A wildcard `?` is one UTF-16 unit,
  // an empty cell matches no pattern, and lookups and SEARCH read `~` before
  // any character as making it literal (Excel 16.0.20625).
  COUNTIF: {
    boundary:
      'AND(COUNTIF(C1,">1")=0,ERROR.TYPE(COUNTIF(C1,REPT("a",256)))=3,COUNTIF(C1,"<>"&REPT("a",253))=1,COUNTIF(D1:D2,"*")=0)',
  },
  COUNTIFS: { boundary: 'AND(COUNTIFS(C1,">1")=0,ERROR.TYPE(COUNTIFS(C1,"*"&REPT("a",255)))=3)' },
  // The sum range takes its size from the one-cell criteria range, so only B1 is summed.
  SUMIF: { boundary: 'AND(SUMIF(C1,"<1",B1:B3)=1,ERROR.TYPE(SUMIF(C1,REPT("a",256)))=3)' },
  MAXIFS: { boundary: 'AND(MAXIFS(C1,C1,0)=0,ERROR.TYPE(MAXIFS(C1,C1,REPT("a",256)))=3)' },
  SEARCH: {
    boundary:
      'AND(SEARCH(C1,"10")=2,SEARCH(REPT("a",255),REPT("a",300))=1,ERROR.TYPE(SEARCH(REPT("a",256),REPT("a",300)))=3,SEARCH("x~y","xy")=1)',
  },
  FIND: {
    boundary:
      'AND(FIND(C1,"10")=2,FIND(REPT("a",300),REPT("a",301))=1,FIND(REPT("a",3000)&"b",REPT("a",30000)&"b")=27001)',
  },
  MATCH: {
    boundary:
      'AND(MATCH(C1,{1,0},0)=2,ERROR.TYPE(MATCH(REPT("a",256),{"a"},0))=3,MATCH("*"&C1,{1,"x0"},0)=2,MATCH("~a",{"~a","a"},0)=2)',
  },
  VLOOKUP: {
    boundary:
      'AND(VLOOKUP(C1,{0,5},2,FALSE)=5,ERROR.TYPE(VLOOKUP(REPT("a",256),{"a"},1,FALSE))=3,VLOOKUP("?"&C1,{"a0",5;"b",6},2,FALSE)=5)',
  },
  XLOOKUP: {
    boundary:
      'AND(XLOOKUP(C1,{0,1},{5,6})=5,XLOOKUP("*"&REPT("a",300),HSTACK("b","x"&REPT("a",300)),{1,2},,2)=2)',
  },
  XMATCH: {
    boundary:
      'AND(XMATCH(C1,{1,0})=2,XMATCH(REPT("a",300),HSTACK("b",REPT("a",300)))=2,XMATCH("x~y",{"x~y","xy"},2)=2)',
  },
  INDEX: { boundary: "INDEX(C1,1,1)=0" },
  ROW: { boundary: "ROW(C1)=1" },
  ROWS: { boundary: "ROWS(C1)=1" },
  COLUMN: { boundary: "COLUMN(C1)=3" },
  COLUMNS: { boundary: "COLUMNS(C1)=1" },
  OFFSET: {
    empty: "OFFSET(A1,C1,1)=1",
    mixed: "OFFSET(A1,C1,1)=3",
    error:
      'AND(ISERROR(OFFSET(A1,1/0,0)),ISERROR(OFFSET(A1,-1,0)),ISERROR(OFFSET(A1,0,0,0)),ISERROR(OFFSET(A1,"bad",0)))',
    boundary: "OFFSET(A1,C1,C1)=-100",
    "range-array": "SUM(OFFSET(C1:C2,0,0))=3",
  },
  INDIRECT: {
    empty: "ISERROR(INDIRECT(C1))",
    mixed: 'INDIRECT("B"&C1)=2',
    error:
      'AND(ISERROR(INDIRECT("not a reference")),ISERROR(INDIRECT("A0")),ISERROR(INDIRECT("[missing.xlsx]Sheet1!A1")),ISERROR(INDIRECT(1/0)))',
    boundary: 'INDIRECT("R1C1",FALSE)=-100',
    "range-array": 'SUM(INDIRECT("B1:B"&SUM(C1:C2)))=6',
  },
  AREAS: {
    empty: "AREAS(C1)=1",
    mixed: "AREAS((C1,C2))=2",
    boundary: "AREAS(C1:C1048576)=1",
    "range-array": "AREAS((C1:C2,C1:C2,C1))=3",
  },
  // N and T read the top-left cell of a range: 1, which T shows as "".
  N: {
    "range-array": "N(C1:C2)=1",
    boundary: 'AND(N(C1)=0,ISERROR(N(REPT("a",256))))',
  },
  T: {
    "range-array": 'T(C1:C2)=""',
    boundary: 'AND(T(C1)="",ISERROR(T(REPT("a",256))))',
  },
  // SEQUENCE and HYPERLINK lift over a range; each SEQUENCE element keeps
  // the top-left value of its own sequence, 1.
  SEQUENCE: { "range-array": "AND(ROWS(SEQUENCE(C1:C2,2))=2,SUM(SEQUENCE(C1:C2,2))=2)" },
  HYPERLINK: {
    "range-array": 'AND(ROWS(HYPERLINK(C1:C2,"Docs"))=2,INDEX(HYPERLINK(C1:C2,"Docs"),2)="Docs")',
  },
  // Random results cannot equal a baseline call, so each category pins an
  // interval with one integer instead. RANDBETWEEN came from the Analysis
  // ToolPak, which refuses a reference to more than one cell.
  RANDBETWEEN: {
    empty: "RANDBETWEEN(C1,0)=0",
    mixed: "RANDBETWEEN(C1,2)=2",
    boundary: "RANDBETWEEN(C1,C1)=0",
    "range-array": "ISERROR(RANDBETWEEN(C1:C2,6))",
  },
  // A range in the selecting argument or the lookup value gives one result
  // for each cell.
  IF: { "range-array": "AND(ROWS(IF(C1:C2,1,0))=2,NOT(ISERROR(IF(C1:C2,1,0))))" },
  IFNA: { "range-array": "AND(ROWS(IFNA(C1:C2,0))=2,NOT(ISERROR(IFNA(C1:C2,0))))" },
  IFS: { "range-array": "AND(ROWS(IFS(C1:C2,1))=2,NOT(ISERROR(IFS(C1:C2,1))))" },
  SWITCH: {
    "range-array":
      'AND(ROWS(SWITCH(C1:C2,1,"a",2,"b","c"))=2,NOT(ISERROR(SWITCH(C1:C2,1,"a",2,"b","c"))))',
  },
  CHOOSE: {
    "range-array": 'AND(ROWS(CHOOSE(C1:C2,"a","b"))=2,NOT(ISERROR(CHOOSE(C1:C2,"a","b"))))',
  },
  HLOOKUP: {
    "range-array": "ROWS(HLOOKUP(C1:C2,A1:B3,2,FALSE))=2",
    boundary:
      'AND(HLOOKUP(C1,{0;5},2,FALSE)=5,ERROR.TYPE(HLOOKUP(REPT("a",256),{"a"},1,FALSE))=3,HLOOKUP("*",{1,"b";2,3},2,FALSE)=3)',
  },
  // FORMULATEXT and ISFORMULA describe the referenced cell, never its value,
  // and corpus inputs are literals. Each takes only a reference, so the error
  // reaches it through OFFSET: Excel refuses `ISFORMULA(1/0)` at entry.
  FORMULATEXT: {
    empty: "ISNA(FORMULATEXT(C1))",
    mixed: "ISNA(FORMULATEXT(C1))",
    error: "ISERROR(FORMULATEXT(OFFSET(A1,1/0,0)))",
    // D4 is the check's own cell, which it reads without a circular reference.
    boundary: 'AND(ISNA(FORMULATEXT(C1)),ISNUMBER(SEARCH("FORMULATEXT(D4)",FORMULATEXT(D4))))',
    // A range gives one result for each cell.
    "range-array": "AND(ROWS(FORMULATEXT(C1:C2))=2,ISNA(FORMULATEXT(C1:C2)))",
  },
  ISFORMULA: {
    empty: "ISFORMULA(C1)=FALSE",
    mixed: "ISFORMULA(C1)=FALSE",
    error: "ISERROR(ISFORMULA(OFFSET(A1,1/0,0)))",
    boundary: "AND(ISFORMULA(C1)=FALSE,ISFORMULA(D4))",
    "range-array": "AND(ROWS(ISFORMULA(C1:C2))=2,ISFORMULA(C1:C2)=FALSE)",
  },
  // A LAMBDA parameter is a name: Excel refuses `LAMBDA(1/0,…)`,
  // `LAMBDA(C1:C2,…)` and `LAMBDA(C1,…)` (an R1C1 reference) at entry, so the
  // input goes in the calculation (each verified in Excel 16.0.20625).
  LAMBDA: {
    empty: "LAMBDA(x,x+C1)(1)=1",
    mixed: 'LAMBDA(x,x&C1)(1)="12"',
    error: "ISERROR(LAMBDA(x,x+1/0)(1))",
    boundary: "LAMBDA(x,x*C1)(5)=0",
    "range-array": "LAMBDA(x,ROWS(C1:C2)*x)(1)=2",
  },
  CELL: {
    empty: 'CELL("type",C1)="b"',
    mixed: 'CELL("type",C1)="l"',
    boundary: 'AND(CELL("contents",C1)=0,CELL("address",D4)="$D$4")',
    "range-array": 'CELL("row",C1:C2)=1',
  },
  // A function that takes no argument has none to vary, so each category
  // states a property of its result beside the category's input. The
  // category in REFUSED_ARGUMENT_CATEGORY gives it the input as an argument.
  PI: {
    empty: "PI()+C1=PI()",
    mixed: "PI()*C1=2*PI()",
    boundary: "ROUND(PI(),14)+C1=3.14159265358979",
    "range-array": "SUM(PI()*C1:C2)=3*PI()",
  },
  TRUE: {
    empty: "TRUE()+C1=1",
    mixed: "TRUE()*C1=2",
    boundary: "AND(TRUE()+C1=1,TRUE()<>1)",
    "range-array": "SUM(TRUE()*C1:C2)=3",
  },
  FALSE: {
    empty: "FALSE()+C1=0",
    mixed: "FALSE()*C1=0",
    boundary: "AND(FALSE()+C1=0,FALSE()<>C1)",
    "range-array": "SUM(FALSE()+C1:C2)=3",
  },
  TODAY: {
    empty: "TODAY()+C1=TODAY()",
    mixed: "TODAY()+C1-TODAY()=2",
    boundary: "TODAY()+C1=INT(NOW())",
    "range-array": "SUM(TODAY()+C1:C2)=2*TODAY()+3",
  },
  NOW: {
    empty: "NOW()+C1=NOW()",
    mixed: "NOW()*C1=2*NOW()",
    boundary: "INT(NOW())+C1=TODAY()",
    "range-array": "SUM(NOW()*C1:C2)=3*NOW()",
  },
  RAND: {
    empty: "AND(RAND()+C1>=0,RAND()+C1<1)",
    mixed: "RAND()*C1<2",
    boundary: "INT(RAND())=C1",
    "range-array": "AND(RAND()+C1:C2<C1:C2+1)",
  },
  NA: {
    empty: "ISNA(NA()+C1)",
    mixed: "ISNA(NA()&C1)",
    error: "AND(ERROR.TYPE(NA())=7,ERROR.TYPE(1/0)=2)",
    "range-array": "AND(ISNA(NA()+C1:C2))",
  },
  // Functions probed with Microsoft's examples whose blank, text, zero or
  // two-cell input differs from their semantics profile.
  // A single error value gives that error (verified in Excel 16.0.20625).
  ARRAYTOTEXT: {
    error: "ISERROR(ARRAYTOTEXT(1/0,0))",
  },
  // A probability of 1 is #NUM! (verified in Excel 16.0.20625).
  "BETA.INV": {
    "range-array": "ISERROR(INDEX(BETA.INV(C1:C2,8,10,1,3),1))",
  },
  BETAINV: {
    "range-array": "ISERROR(INDEX(BETAINV(C1:C2,8,10,1,3),1))",
  },
  BYCOL: {
    boundary: "BYCOL(C1,LAMBDA(array,MAX(array)))=0",
  },
  BYROW: {
    boundary: "BYROW(C1,LAMBDA(array,MAX(array)))=0",
  },
  CHIINV: {
    "range-array": "NOT(ISERROR(INDEX(CHIINV(C1:C2,10),1)))",
  },
  "CHISQ.INV.RT": {
    "range-array": "NOT(ISERROR(INDEX(CHISQ.INV.RT(C1:C2,10),1)))",
  },
  COMBIN: {
    "range-array": "AND(ISERROR(INDEX(COMBIN(C1:C2,2),1)),INDEX(COMBIN(C1:C2,2),2)=1)",
  },
  EXPAND: {
    empty: "INDEX(EXPAND(C1,3,3),1,1)=0",
    mixed: 'INDEX(EXPAND(C1,3,3),1,1)="2"',
    boundary: "INDEX(EXPAND(C1,3,3),1,1)=0",
    "range-array": "INDEX(EXPAND(C1:C2,3,3),2,1)=2",
  },
  "F.INV.RT": {
    "range-array": "NOT(ISERROR(INDEX(F.INV.RT(C1:C2,6,4),1)))",
  },
  FINV: {
    "range-array": "NOT(ISERROR(INDEX(FINV(C1:C2,6,4),1)))",
  },
  // FORECAST.ETS takes a blank or zero target as date 0, before the timeline,
  // and the codes after it as whole numbers; a text code is read as a number
  // (each verified in Excel 16.0.20625).
  "FORECAST.ETS": {
    empty:
      "ERROR.TYPE(FORECAST.ETS(C1,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}))=6",
    mixed:
      "FORECAST.ETS(C1,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13})=FORECAST.ETS(2,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13})",
    boundary:
      "ERROR.TYPE(FORECAST.ETS(C1,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}))=6",
    "range-array":
      "INDEX(FORECAST.ETS(C1:C2,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13}),2)=FORECAST.ETS(2,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13})",
  },
  "FORECAST.ETS.CONFINT": {
    empty:
      "FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,C1)=FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,0)",
    mixed:
      "FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,C1)=FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,2)",
    boundary:
      "FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,C1)=FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,0)",
    "range-array":
      "INDEX(FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,C1:C2),2)=FORECAST.ETS.CONFINT(14,{3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},0.95,2)",
  },
  "FORECAST.ETS.SEASONALITY": {
    empty:
      "FORECAST.ETS.SEASONALITY({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1)=2",
    mixed:
      "ERROR.TYPE(FORECAST.ETS.SEASONALITY({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1))=6",
    boundary:
      "FORECAST.ETS.SEASONALITY({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1)=2",
    "range-array":
      "INDEX(FORECAST.ETS.SEASONALITY({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1:C2),1)=2",
  },
  "FORECAST.ETS.STAT": {
    empty:
      "ERROR.TYPE(FORECAST.ETS.STAT({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1))=6",
    mixed:
      "FORECAST.ETS.STAT({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1)=0.001",
    boundary:
      "ERROR.TYPE(FORECAST.ETS.STAT({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1))=6",
    "range-array":
      "INDEX(FORECAST.ETS.STAT({3,7,4,8,6,9,5,11,7,12,8,13,9},{1,2,3,4,5,6,7,8,9,10,11,12,13},C1:C2),2)=0.001",
  },
  "FORECAST.LINEAR": {
    empty:
      "FORECAST.LINEAR(C1,{6,7,9,15,21},{20,28,31,38,40})=FORECAST.LINEAR(0,{6,7,9,15,21},{20,28,31,38,40})",
    mixed:
      "FORECAST.LINEAR(C1,{6,7,9,15,21},{20,28,31,38,40})=FORECAST.LINEAR(2,{6,7,9,15,21},{20,28,31,38,40})",
  },
  HSTACK: {
    empty: 'INDEX(HSTACK(C1,{"AA","BB","CC";"DD","EE","FF"}),1,1)=0',
    mixed: 'INDEX(HSTACK(C1,{"AA","BB","CC";"DD","EE","FF"}),1,1)="2"',
    error: 'ISERROR(INDEX(HSTACK(1/0,{"AA","BB","CC";"DD","EE","FF"}),1,1))',
    boundary: 'INDEX(HSTACK(C1,{"AA","BB","CC";"DD","EE","FF"}),1,1)=0',
  },
  ISOMITTED: {
    error: "ISOMITTED(1/0)=FALSE",
  },
  MAP: {
    boundary: "MAP(C1,LAMBDA(a,IF(a>4,a*a,a)))=0",
  },
  MDETERM: {
    boundary: "MDETERM(C1)=0",
  },
  // RANDARRAY draws new numbers for each call, so its properties are of
  // shapes and errors: an empty array is #CALC! (ERROR.TYPE 14), and a range
  // of counts runs it once for each cell (verified in Excel 16.0.20625).
  RANDARRAY: {
    empty: "ERROR.TYPE(RANDARRAY(C1))=14",
    mixed: "ROWS(RANDARRAY(C1))=2",
    boundary: "ERROR.TYPE(RANDARRAY(C1))=14",
    "range-array": "ROWS(RANDARRAY(C1:C2))=2",
  },
  // Text that is not XML is #VALUE!, and a range runs FILTERXML once for
  // each cell (verified in Excel 16.0.20625).
  FILTERXML: {
    empty: 'ISERROR(FILTERXML(C1,"//a"))',
    mixed: 'ISERROR(FILTERXML(C1,"//a"))',
    boundary: 'ISERROR(FILTERXML(C1,"//a"))',
    "range-array": 'ROWS(FILTERXML(C1:C2,"//a"))=2',
  },
  // Excel returns #N/A for every reference to cells without furigana
  // (verified in Excel 16.0.20625).
  PHONETIC: {
    empty: "ISNA(PHONETIC(C1))",
    mixed: "ISNA(PHONETIC(C1))",
    boundary: "ISNA(PHONETIC(C1))",
    "range-array": "ISNA(PHONETIC(C1:C2))",
  },
  // The Euro Currency Tools add-in refuses a range of more than one cell
  // with #VALUE! (verified in Excel 16.0.20625).
  EUROCONVERT: {
    "range-array": 'ISERROR(EUROCONVERT(C1:C2,"DEM","EUR"))',
  },
  "T.INV.2T": {
    "range-array": "NOT(ISERROR(INDEX(T.INV.2T(C1:C2,60),1)))",
  },
  TINV: {
    "range-array": "NOT(ISERROR(INDEX(TINV(C1:C2,60),1)))",
  },
  // An empty cell is empty text, without quotes (verified in Excel 16.0.20625).
  VALUETOTEXT: {
    empty: 'VALUETOTEXT(C1,1)=""',
    error: "ISTEXT(VALUETOTEXT(1/0,1))",
  },
  VSTACK: {
    empty: 'INDEX(VSTACK(C1,{"AA","BB","CC";"DD","EE","FF"}),1,1)=0',
    mixed: 'INDEX(VSTACK(C1,{"AA","BB","CC";"DD","EE","FF"}),1,1)="2"',
    error: 'ISERROR(INDEX(VSTACK(1/0,{"AA","BB","CC";"DD","EE","FF"}),1,1))',
    boundary: 'INDEX(VSTACK(C1,{"AA","BB","CC";"DD","EE","FF"}),1,1)=0',
    "range-array": 'INDEX(VSTACK(C1:C2,{"AA","BB","CC";"DD","EE","FF"}),2,1)=2',
  },
};

/**
 * The category in which a function that takes no argument is given the
 * category's input as one. Excel refuses `=PI(1)` when it is entered;
 * Sheetwrite's formula bar flags the call, and the cell shows #VALUE!.
 */
const REFUSED_ARGUMENT_CATEGORY: Readonly<
  Record<string, Exclude<SemanticCategory, "mutation" | "normal">>
> = {
  PI: "error",
  TRUE: "error",
  FALSE: "error",
  TODAY: "error",
  NOW: "error",
  RAND: "error",
  NA: "boundary",
};

/**
 * Functions whose first argument must be a reference. Excel refuses the
 * error category's call, which gives it `1/0`, when the formula is entered
 * (`=COUNTIF(1/0,">1")`) and removes it from a workbook it opens, so these
 * checks stay out of the Excel workbook; Sheetwrite's formula bar refuses
 * them too, and a loaded file's cell shows #VALUE!.
 */
const REFUSED_REFERENCE_ARGUMENT: ReadonlySet<string> = new Set(
  [
    "COUNTIF COUNTIFS SUMIF SUMIFS AVERAGEIF AVERAGEIFS MAXIFS MINIFS COUNTBLANK ROW COLUMN AREAS PHONETIC",
    "DAVERAGE DCOUNT DCOUNTA DGET DMAX DMIN DPRODUCT DSTDEV DSTDEVP DSUM DVAR DVARP",
  ]
    .join(" ")
    .split(" "),
);

/** The input each category passes to the function it checks. */
const CATEGORY_ARGUMENT: Readonly<
  Record<Exclude<SemanticCategory, "mutation" | "normal">, string>
> = {
  empty: "C1",
  mixed: "C1",
  error: "1/0",
  boundary: "C1",
  "range-array": "C1:C2",
};

/**
 * Functions whose direct category call is an error in Excel. A single cell
 * is a 1 × 1 array to the array functions, so SORT, UNIQUE, TRANSPOSE, TAKE,
 * CHOOSECOLS and CHOOSEROWS are not listed; DROP of its only row is #CALC!.
 */
const DIRECT_ERROR_EXPECTATIONS: Readonly<
  Partial<Record<Exclude<SemanticCategory, "mutation" | "normal">, ReadonlySet<string>>>
> = {
  empty: new Set(
    "IFS DATEVALUE SUMIFS AVERAGEIF AVERAGEIFS MATCH VLOOKUP HLOOKUP XLOOKUP FILTER LN LOG LOG10 SUBTOTAL CHAR CODE UNICHAR UNICODE TIMEVALUE LARGE SMALL RANK.EQ PERCENTILE.INC QUARTILE.INC CORREL COVARIANCE.S COVARIANCE.P MAXIFS MINIFS XMATCH CHOOSE ADDRESS SEQUENCE DROP IRR RATE ACCRINT AGGREGATE AMORDEGRC AMORLINC AVEDEV BESSELK BESSELY BETA.DIST BETA.INV BETADIST BETAINV BINOM.DIST.RANGE CHIINV CHISQ.INV.RT CHISQ.TEST CHITEST COMBIN COMBINA CONFIDENCE CONFIDENCE.NORM CONFIDENCE.T COUPNUM COVAR CUMIPMT CUMPRINC DAVERAGE DCOUNT DCOUNTA DEVSQ DGET DMAX DMIN DPRODUCT DSTDEV DSTDEVP DSUM DURATION DVAR DVARP EFFECT F.INV.RT F.TEST FINV FTEST GAMMA GAMMALN GAMMALN.PRECISE GETPIVOTDATA GROUPBY GROWTH HARMEAN IMARGUMENT IMCOT IMCSC IMCSCH IMLN IMLOG10 IMLOG2 INTERCEPT KURT LAMBDA LINEST LOGEST LOGINV LOGNORM.DIST LOGNORM.INV LOGNORMDIST MAKEARRAY MDETERM MDURATION MINVERSE MIRR MMULT MODE MODE.MULT MUNIT NOMINAL NORM.INV NORM.S.INV NORMINV NORMSINV ODDFPRICE ODDFYIELD ODDLPRICE ODDLYIELD PDURATION PEARSON PERCENTILE PERCENTILE.EXC PERCENTRANK PERCENTRANK.EXC PERCENTRANK.INC PERMUT PIVOTBY PRICE PRICEMAT PROB QUARTILE QUARTILE.EXC RANK RANK.AVG RECEIVED REGEXEXTRACT RRI RSQ SKEW SKEW.P SLOPE SORTBY STDEV STDEVP STEYX SUMX2MY2 SUMX2PY2 SUMXMY2 T.INV T.INV.2T T.TEST TBILLEQ TBILLPRICE TBILLYIELD TINV TREND TRIMMEAN TTEST VAR VARP XIRR YIELD YIELDMAT Z.TEST ZTEST XNPV SERIESSUM ARRAYTOTEXT TEXTSPLIT TEXTAFTER TEXTBEFORE MODE.SNGL WRAPCOLS WRAPROWS".split(
      " ",
    ),
  ),
  mixed: new Set(
    "IF NOT IFS DATEVALUE SUMIFS AVERAGEIF AVERAGEIFS MATCH VLOOKUP HLOOKUP XLOOKUP FILTER FIND SEARCH TIMEVALUE RANK.EQ CORREL COVARIANCE.S COVARIANCE.P MAXIFS MINIFS XMATCH DROP IRR AGGREGATE AMORDEGRC AMORLINC AVEDEV BETA.INV BETAINV BIN2DEC BIN2HEX BIN2OCT BINOM.DIST.RANGE CHIINV CHISQ.INV CHISQ.INV.RT CHISQ.TEST CHITEST CONFIDENCE CONFIDENCE.NORM CONFIDENCE.T COVAR DAVERAGE DCOUNT DCOUNTA DEVSQ DGET DMAX DMIN DPRODUCT DSTDEV DSTDEVP DSUM DVAR DVARP F.INV F.INV.RT F.TEST FINDB FINV FISHER FTEST GAMMA.INV GAMMAINV GETPIVOTDATA GROUPBY GROWTH HARMEAN INTERCEPT KURT LAMBDA LINEST LOGEST LOGINV LOGNORM.INV MDETERM MINVERSE MIRR MMULT MODE MODE.MULT NORM.INV NORM.S.INV NORMINV NORMSINV ODDFPRICE ODDFYIELD ODDLPRICE ODDLYIELD PEARSON PERCENTILE.EXC PERCENTRANK.EXC PERCENTRANK.INC PERMUT PIVOTBY PROB QUARTILE.EXC RANK.AVG RECEIVED REGEXEXTRACT RSQ SEARCHB SKEW SKEW.P SLOPE SORTBY STDEV STDEVP STEYX SUMX2MY2 SUMX2PY2 SUMXMY2 T.INV T.INV.2T T.TEST TBILLEQ TBILLPRICE TBILLYIELD TEXTAFTER TEXTBEFORE TINV TREND TRIMMEAN TTEST VAR VARP XIRR Z.TEST ZTEST PERCENTILE QUARTILE PERCENTRANK ACCRINT COUPNUM PRICE PRICEMAT YIELD YIELDMAT".split(
      " ",
    ),
  ),
  boundary: new Set(
    "IFS DATEVALUE SUMIFS AVERAGEIF AVERAGEIFS MATCH VLOOKUP HLOOKUP XLOOKUP FILTER LN LOG LOG10 SUBTOTAL FIND SEARCH CHAR UNICHAR TIMEVALUE RANK.EQ GEOMEAN CORREL COVARIANCE.S COVARIANCE.P MAXIFS MINIFS XMATCH CHOOSE ADDRESS SEQUENCE DROP IRR RATE ACCRINT AGGREGATE AMORDEGRC AMORLINC BESSELK BESSELY BETA.DIST BETA.INV BETADIST BETAINV BINOM.DIST.RANGE CHIINV CHISQ.INV.RT CHISQ.TEST CHITEST COMBIN COMBINA CONFIDENCE CONFIDENCE.NORM CONFIDENCE.T COUPNUM COVAR CUMIPMT CUMPRINC DAVERAGE DCOUNT DCOUNTA DGET DMAX DMIN DPRODUCT DSTDEV DSTDEVP DSUM DURATION DVAR DVARP EFFECT F.INV.RT F.TEST FINDB FINV FTEST GAMMA GAMMALN GAMMALN.PRECISE GETPIVOTDATA GROUPBY GROWTH HARMEAN IMARGUMENT IMCOT IMCSC IMCSCH IMLN IMLOG10 IMLOG2 INTERCEPT KURT LAMBDA LOGEST LOGINV LOGNORM.DIST LOGNORM.INV LOGNORMDIST MAKEARRAY MDURATION MINVERSE MIRR MMULT MODE MODE.MULT MUNIT NOMINAL NORM.INV NORM.S.INV NORMINV NORMSINV ODDFPRICE ODDFYIELD ODDLPRICE ODDLYIELD PDURATION PEARSON PERCENTRANK PERCENTRANK.EXC PERCENTRANK.INC PERMUT PIVOTBY PRICE PRICEMAT PROB QUARTILE.EXC RANK RANK.AVG RECEIVED REGEXEXTRACT RRI RSQ SEARCHB SKEW SKEW.P SLOPE SORTBY STDEV STEYX SUMX2MY2 SUMX2PY2 SUMXMY2 T.INV T.INV.2T T.TEST TBILLEQ TBILLPRICE TBILLYIELD TEXTAFTER TEXTBEFORE TINV TREND TTEST VAR XIRR YIELD YIELDMAT Z.TEST ZTEST XNPV SERIESSUM".split(
      " ",
    ),
  ),
  "range-array": new Set(
    "DATEVALUE SUMIFS AVERAGEIFS MATCH VLOOKUP XLOOKUP FILTER SUMPRODUCT FIND SEARCH TIMEVALUE RANK.EQ CORREL COVARIANCE.S COVARIANCE.P MAXIFS MINIFS XMATCH IRR AGGREGATE AMORDEGRC AMORLINC BINOM.DIST.RANGE CHISQ.INV CHISQ.TEST CHITEST COMBIN CONFIDENCE CONFIDENCE.NORM CONFIDENCE.T COVAR DAVERAGE DCOUNT DCOUNTA DGET DMAX DMIN DPRODUCT DSTDEV DSTDEVP DSUM DVAR DVARP F.INV FINDB FISHER GAMMA.INV GAMMAINV GETPIVOTDATA GROUPBY GROWTH INTERCEPT KURT LAMBDA LINEST LOGEST LOGINV LOGNORM.INV MDETERM MINVERSE MIRR MMULT MODE MODE.MULT NORM.INV NORM.S.INV NORMINV NORMSINV ODDFPRICE ODDFYIELD ODDLPRICE ODDLYIELD PEARSON PERCENTRANK.EXC PERMUT PIVOTBY PROB QUARTILE.EXC RANK.AVG RECEIVED REGEXEXTRACT RSQ SCAN SEARCHB SKEW SKEW.P SLOPE SORTBY STEYX SUMX2MY2 SUMX2PY2 SUMXMY2 T.INV T.TEST TBILLEQ TBILLPRICE TBILLYIELD TEXTAFTER TEXTBEFORE TREND TTEST XIRR MROUND QUOTIENT ISEVEN ISODD EDATE EOMONTH WEEKNUM YEARFRAC WORKDAY NETWORKDAYS WORKDAY.INTL NETWORKDAYS.INTL CUMIPMT CUMPRINC DOLLARDE DOLLARFR EFFECT NOMINAL FVSCHEDULE XNPV FACTDOUBLE SERIESSUM SQRTPI BIN2DEC BIN2HEX BIN2OCT DEC2BIN DEC2HEX DEC2OCT HEX2BIN HEX2DEC HEX2OCT OCT2BIN OCT2DEC OCT2HEX DELTA GESTEP ERF ERF.PRECISE ERFC ERFC.PRECISE COMPLEX IMABS IMAGINARY IMARGUMENT IMCONJUGATE IMCOS IMCOSH IMCOT IMCSC IMCSCH IMDIV IMEXP IMLN IMLOG10 IMLOG2 IMPOWER IMREAL IMSEC IMSECH IMSIN IMSINH IMSQRT IMSUB IMTAN BESSELI BESSELJ BESSELK BESSELY CONVERT ACCRINT ACCRINTM COUPDAYBS COUPDAYS COUPDAYSNC COUPNCD COUPNUM COUPPCD DISC DURATION INTRATE MDURATION PRICE PRICEDISC PRICEMAT YIELD YIELDDISC YIELDMAT".split(
      " ",
    ),
  ),
};

interface CategoryContract {
  blank: string;
  text: string;
  range: string;
}

interface InventorySubject {
  subject: FormulaSubject;
  family: string;
  source: CaseSource;
  assertions: readonly [string, string];
  argumentsSource: string;
  operator?: FormulaInventoryOperator;
  inputs: FormulaInputs;
  categoryContract?: CategoryContract;
}

function source_with_checksum(source: Omit<CaseSource, "sha256">): CaseSource {
  return { ...source, sha256: sha256(source) };
}

function finalized_case(entry: CaseWithoutChecksum): ConformanceCase {
  return entry;
}

function assert_inventory(inventory: FormulaInventory): void {
  if (inventory.contract !== "sheetwrite.formula-capabilities" || inventory.version !== 1) {
    throw new Error("Formula inventory contract/version is invalid");
  }
  if (!Array.isArray(inventory.functions) || !Array.isArray(inventory.operators)) {
    throw new Error("Formula inventory must declare typed function and operator denominators");
  }
  const names = new Set<string>();
  for (const entry of [...inventory.functions, ...inventory.operators]) {
    const kind = "token" in entry ? "operator" : "function";
    if (entry.contractStatus !== "supported" && entry.contractStatus !== "required-supported") {
      throw new Error(`${kind} ${entry.canonical}: unsupported inventory entry in supported list`);
    }
    const identity = `${kind}:${entry.canonical}`;
    if (names.has(identity)) throw new Error(`Duplicate inventory identity ${identity}`);
    names.add(identity);
    if (!inventory.families[entry.family]) {
      throw new Error(`${identity}: missing inventory family ${entry.family}`);
    }
  }
}

export function supportedInventorySubjects(inventory: FormulaInventory): InventorySubject[] {
  assert_inventory(inventory);
  const functions = inventory.functions.map((entry: FormulaInventoryFunction): InventorySubject => {
    const family = inventory.families[entry.family];
    if (!family) throw new Error(`function:${entry.canonical}: missing family ${entry.family}`);
    const source = inventory.sources[family.source];
    if (!source) throw new Error(`function:${entry.canonical}: missing source ${family.source}`);
    const example = DOCUMENTED_EXAMPLES[entry.canonical];
    const arguments_source =
      ARGUMENTS_BY_FUNCTION[entry.canonical] ??
      example?.arguments ??
      ARGUMENTS_BY_SIGNATURE[entry.signature];
    if (arguments_source === undefined) {
      throw new Error(
        `function:${entry.canonical}: signature ${entry.signature} has no independent probe`,
      );
    }
    const semantics = inventory.semanticsProfiles[entry.semantics] as
      | {
          shape?: { range?: string };
          coercion?: { blank?: string; text?: string };
        }
      | undefined;
    if (
      typeof semantics?.shape?.range !== "string" ||
      typeof semantics.coercion?.blank !== "string" ||
      typeof semantics.coercion.text !== "string"
    ) {
      throw new Error(`function:${entry.canonical}: incomplete category semantics profile`);
    }
    const assertions = authoredAssertions(entry.canonical);
    return {
      subject: { kind: "function", name: entry.canonical },
      family: entry.family,
      // A function probed with Microsoft's documented example cites that page.
      source: source_with_checksum(
        example === undefined
          ? {
              title: source.title,
              section: family.section,
              url: source.link,
              license: SPEC_LICENSE,
              authorship: "spec-derived",
            }
          : {
              title: `Microsoft Support: ${entry.canonical} function`,
              section: "Example",
              url: example.url,
              license: SPEC_LICENSE,
              authorship: "spec-derived",
            },
      ),
      assertions,
      argumentsSource: arguments_source,
      inputs: [
        ...(BASE_INPUT_REFERENCE.test(`${arguments_source},${assertions.join(",")}`)
          ? BASE_INPUTS
          : []),
        ...(example?.inputs ?? []),
      ],
      categoryContract: {
        blank: semantics.coercion.blank,
        text: semantics.coercion.text,
        range: semantics.shape.range,
      },
    };
  });
  const operators = inventory.operators.map((entry): InventorySubject => {
    const source = inventory.sources[entry.source];
    if (!source) throw new Error(`operator:${entry.canonical}: missing source ${entry.source}`);
    const assertions = OPERATOR_ASSERTIONS[entry.canonical];
    if (!assertions) throw new Error(`Missing authored operator assertions for ${entry.canonical}`);
    return {
      subject: { kind: "operator", name: entry.canonical },
      family: entry.family,
      source: source_with_checksum({
        title: source.title,
        section: entry.section,
        url: source.link,
        license: SPEC_LICENSE,
        authorship: "spec-derived",
      }),
      assertions,
      argumentsSource: "",
      operator: entry,
      inputs: BASE_INPUT_REFERENCE.test(assertions.join(",")) ? BASE_INPUTS : [],
    };
  });
  return [...functions, ...operators];
}

/**
 * Index of the comma after the first argument, or -1 when there is one
 * argument. Commas inside text, parentheses and array constants (`{1,2}`)
 * do not end it.
 */
function first_argument_end(arguments_source: string): number {
  let depth = 0;
  let quoted = false;
  for (let index = 0; index < arguments_source.length; index++) {
    const character = arguments_source[index];
    if (character === '"') quoted = !quoted;
    else if (quoted) continue;
    else if (character === "(" || character === "{") depth += 1;
    else if (character === ")" || character === "}") depth -= 1;
    else if (depth === 0 && character === ",") return index;
  }
  return -1;
}

function replace_first_argument(arguments_source: string, replacement: string): string {
  if (arguments_source.length === 0) return arguments_source;
  const end = first_argument_end(arguments_source);
  return end === -1 ? replacement : `${replacement}${arguments_source.slice(end)}`;
}

function remove_first_argument(arguments_source: string): string {
  const end = first_argument_end(arguments_source);
  return end === -1 ? "" : arguments_source.slice(end + 1);
}

function operator_category_expression(
  operator: FormulaInventoryOperator,
  replacement: string,
): string {
  if (operator.fixity === "prefix") return `${operator.token}${replacement}`;
  if (operator.fixity === "postfix") return `${replacement}${operator.token}`;
  return `${replacement}${operator.token}1`;
}

interface CategoryFormula {
  formula: string;
  inputs: FormulaInputs;
  oracle: string;
  /** The result when it is not the property's `TRUE`. */
  expected?: ConformanceCase["expected"];
  /** Excel refuses the formula at entry; see `ConformanceCase.refusedAtEntry`. */
  refusedAtEntry?: true;
}

/**
 * A category of a function that takes no argument: a property of its result
 * beside the category's input, or the call refused for an argument. The
 * second variant gives the refused call two arguments, so the two cases differ.
 */
function zero_argument_formula(
  category: Exclude<SemanticCategory, "mutation" | "normal">,
  subject: InventorySubject,
  variant: 0 | 1,
  inputs: FormulaInputs,
): CategoryFormula {
  const name = subject.subject.name;
  if (REFUSED_ARGUMENT_CATEGORY[name] === category) {
    const argument = CATEGORY_ARGUMENT[category];
    return {
      formula: `=${name}(${variant === 0 ? argument : `${argument},${argument}`})`,
      inputs,
      oracle:
        "Excel refuses an argument to a function that takes none when the formula is entered; Sheetwrite flags the call and the cell shows #VALUE!.",
      expected: { type: "error", error: "#VALUE!" },
      refusedAtEntry: true,
    };
  }
  const property = CATEGORY_ASSERTIONS_BY_FUNCTION[name]?.[category];
  if (!property) {
    throw new Error(
      `function:${name}: no authored ${category} property for a function without arguments`,
    );
  }
  return {
    formula: `=AND(${subject.assertions[variant]},${property})`,
    inputs,
    oracle: "Authored result and a property of the result beside the category input.",
  };
}

function category_formula(
  category: Exclude<SemanticCategory, "mutation">,
  subject: InventorySubject,
  variant: 0 | 1,
): CategoryFormula {
  const assertion = subject.assertions[variant];
  if (category === "normal") {
    return {
      formula: `=${assertion}`,
      inputs: subject.inputs,
      oracle: "Authored documented result.",
    };
  }
  const category_inputs: FormulaInputs =
    category === "mixed"
      ? [{ cell: "C1", value: "2" }]
      : category === "boundary"
        ? [{ cell: "C1", value: 0 }]
        : category === "range-array"
          ? [
              { cell: "C1", value: 1 },
              { cell: "C2", value: 2 },
            ]
          : [];
  if (subject.subject.kind === "function" && subject.argumentsSource.length === 0) {
    return zero_argument_formula(category, subject, variant, [
      ...subject.inputs,
      ...category_inputs,
    ]);
  }
  if (
    category === "error" &&
    subject.subject.kind === "function" &&
    REFUSED_REFERENCE_ARGUMENT.has(subject.subject.name)
  ) {
    // The second variant wraps the value in parentheses, so the two cases differ.
    const value = variant === 0 ? "1/0" : "(1/0)";
    return {
      formula: `=${subject.subject.name}(${replace_first_argument(subject.argumentsSource, value)})`,
      inputs: subject.inputs,
      oracle:
        "Excel refuses a value where the argument must be a reference when the formula is entered; Sheetwrite's formula bar refuses it too, and the cell of a loaded file shows #VALUE!.",
      expected: { type: "error", error: "#VALUE!" },
      refusedAtEntry: true,
    };
  }
  const direct_override =
    subject.subject.kind === "function"
      ? CATEGORY_ASSERTIONS_BY_FUNCTION[subject.subject.name]?.[category]
      : CATEGORY_ASSERTIONS_BY_OPERATOR[subject.subject.name]?.[category];
  let property = direct_override;
  if (!property && subject.subject.kind === "operator") {
    const operator = subject.operator!;
    if (category === "error") {
      property = `ISERROR(${operator_category_expression(operator, "1/0")})`;
    } else {
      const replacement = category === "range-array" ? "SUM(C1:C2)" : "C1";
      const baseline =
        category === "range-array"
          ? "3"
          : category === "mixed"
            ? operator.token === "&" || ["=", "<>", "<", "<=", ">", ">="].includes(operator.token)
              ? '"2"'
              : "2"
            : category === "empty" && operator.token === "&"
              ? '""'
              : "0";
      property = `IFERROR((${operator_category_expression(operator, replacement)})=(${operator_category_expression(operator, baseline)}),FALSE)`;
    }
  }
  if (!property) {
    const contract = subject.categoryContract!;
    const direct_arguments = replace_first_argument(
      subject.argumentsSource,
      CATEGORY_ARGUMENT[category],
    );
    const direct = `${subject.subject.name}(${direct_arguments})`;
    if (DIRECT_ERROR_EXPECTATIONS[category]?.has(subject.subject.name)) {
      property = `ISERROR(${direct})`;
    } else if (category === "error") {
      property = `ISERROR(${direct})`;
    } else if (category === "range-array") {
      property = contract.range === "rejected" ? `ISERROR(${direct})` : `NOT(ISERROR(${direct}))`;
    } else if (category === "mixed" && contract.text === "function-defined") {
      property = `NOT(ISERROR(${direct}))`;
    } else if (category === "empty" && contract.blank === "function-defined") {
      property = `NOT(ISERROR(${direct}))`;
    } else {
      let baseline_arguments: string;
      if (
        (category === "empty" && contract.blank === "ignored") ||
        (category === "mixed" && contract.text === "ignored-in-ranges")
      ) {
        baseline_arguments = remove_first_argument(subject.argumentsSource);
      } else {
        const baseline_argument =
          category === "mixed"
            ? contract.text === "number-if-parseable"
              ? "2"
              : '"2"'
            : category === "empty"
              ? contract.blank === "empty-text"
                ? '""'
                : contract.blank === "false"
                  ? "FALSE"
                  : "0"
              : "0";
        baseline_arguments = replace_first_argument(subject.argumentsSource, baseline_argument);
      }
      property = `IFERROR((${direct})=(${subject.subject.name}(${baseline_arguments})),FALSE)`;
    }
  }
  return {
    formula: `=AND(${assertion},${property})`,
    inputs: [...subject.inputs, ...category_inputs],
    oracle: "Authored result and direct coercion/shape property.",
  };
}

function generated_formula_cases(inventory: FormulaInventory, count: number): ConformanceCase[] {
  const subjects = supportedInventorySubjects(inventory);
  const primary = subjects.flatMap((subject) =>
    FORMULA_CATEGORIES.map((category) => ({ subject, category, variant: 0 as const })),
  );
  if (subjects.length === 0 || count < primary.length || count > primary.length * 2) {
    throw new Error(
      `Formula denominator ${count} must cover ${subjects.length} supported subjects across authored categories`,
    );
  }
  const secondary = subjects.flatMap((subject) =>
    FORMULA_CATEGORIES.map((category) => ({ subject, category, variant: 1 as const })),
  );
  return [...primary, ...secondary].slice(0, count).map((descriptor) => {
    const { subject, category, variant } = descriptor;
    const property = category_formula(category, subject, variant);
    const stable_name = subject.subject.name.toLowerCase();
    return finalized_case({
      id: `formula.${subject.subject.kind}.${stable_name}.${category}.${variant + 1}`,
      area: "formula",
      dialect: "shared",
      category,
      family: subject.family,
      kind: "formula",
      subject: subject.subject,
      source: subject.source,
      evidence: { kind: "property", basis: "documented-semantics", oracle: property.oracle },
      tolerance: { kind: "exact" },
      inputs: property.inputs,
      formula: property.formula,
      target: "D4",
      expected: property.expected ?? { type: "boolean", value: true },
      ...(property.refusedAtEntry === true ? { refusedAtEntry: true as const } : {}),
      observations: [],
    });
  });
}

function document_source(section: string): CaseSource {
  return source_with_checksum({
    title: "ECMA-376 Office Open XML File Formats",
    section,
    url: ECMA_376_URL,
    license: ORIGINAL_LICENSE,
    authorship: "original",
  });
}

function feature_sequences(features: readonly string[], count: number, min_length = 1): string[][] {
  const sequences: string[][] = [];
  const seen = new Set<string>();
  for (const reverse of [false, true]) {
    for (let length = min_length; length <= features.length; length++) {
      for (let offset = 0; offset < features.length; offset++) {
        const sequence = Array.from(
          { length },
          (_, index) => features[(offset + index) % features.length]!,
        );
        if (reverse) sequence.reverse();
        const key = sequence.join(",");
        if (seen.has(key)) continue;
        seen.add(key);
        sequences.push(sequence);
        if (sequences.length === count) return sequences;
      }
    }
  }
  throw new Error(`Only ${sequences.length} unique operation shapes for ${count} cases`);
}

function generated_mutation_cases(count: number): ConformanceCase[] {
  return feature_sequences(MUTATION_FEATURES, count, 2).map((shape, index) => {
    const sequence = String(index + 1).padStart(3, "0");
    return finalized_case({
      id: `mutation.sequence.${sequence}`,
      area: "mutation",
      feature: "mutation-matrix",
      dialect: "shared",
      category: "mutation",
      family: "document-mutation",
      kind: "mutation",
      source: document_source("Part 1, 18.3 worksheet state transitions"),
      evidence: {
        kind: "property",
        basis: "property-invariant",
        oracle: "Each declared mutation must produce its independently modeled invariant.",
      },
      tolerance: { kind: "exact" },
      operations: shape.map((op) => ({ op })),
      expected: {
        type: "workbook",
        value: { passed: shape.length },
      },
      observations: [],
    });
  });
}

function generated_workbook_cases(count: number): ConformanceCase[] {
  return feature_sequences(WORKBOOK_FEATURES, count).map((shape, index) => {
    const scenario = String(index + 1).padStart(3, "0");
    return finalized_case({
      id: `workbook.scenario.${scenario}`,
      area: "workbook",
      feature: "workbook-matrix",
      dialect: "shared",
      category: index % 2 === 0 ? "normal" : "boundary",
      family: "workbook-state",
      kind: "workbook",
      source: document_source("Part 1, 18.2 workbook and worksheet metadata"),
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "Each declared workbook feature must survive its explicit document operation.",
      },
      tolerance: { kind: "exact" },
      operations: shape.map((op) => ({ op })),
      expected: {
        type: "workbook",
        value: { passed: shape.length },
      },
      observations: [],
    });
  });
}

function open_formula_source(section: string): CaseSource {
  return source_with_checksum({
    title: "OpenDocument v1.3 Part 4 OpenFormula",
    section,
    url: OPENFORMULA_URL,
    license: SPEC_LICENSE,
    authorship: "spec-derived",
  });
}

function canary_cases(inventory: FormulaInventory): ConformanceCase[] {
  const subjects = new Map(
    supportedInventorySubjects(inventory).map((entry) => [
      `${entry.subject.kind}:${entry.subject.name}`,
      entry,
    ]),
  );
  const formula_canary = (entry: Omit<CaseWithoutChecksum, "localCanary">): ConformanceCase =>
    finalized_case({ ...entry, localCanary: true });
  const subject = (kind: FormulaSubject["kind"], name: string): InventorySubject => {
    const value = subjects.get(`${kind}:${name}`);
    if (!value)
      throw new Error(`Canary subject ${kind}:${name} is absent from the typed inventory`);
    return value;
  };
  const add = subject("operator", "add");
  const if_function = subject("function", "IF");
  const countif = subject("function", "COUNTIF");
  const vlookup = subject("function", "VLOOKUP");
  const filter = subject("function", "FILTER");
  const date_source = source_with_checksum({
    title: "Date systems in Excel",
    section: "The 1900 date system",
    url: "https://support.microsoft.com/en-us/office/date-systems-in-excel-e7fe7167-48a9-4b96-bb53-5612a800b487",
    license: SPEC_LICENSE,
    authorship: "spec-derived",
  });
  return [
    formula_canary({
      id: "canary.arithmetic.1-plus-1",
      area: "formula",
      dialect: "shared",
      category: "normal",
      family: add.family,
      kind: "formula",
      subject: add.subject,
      source: add.source,
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "Integer addition has the exact identity 1 + 1 = 2.",
      },
      tolerance: { kind: "exact" },
      inputs: [],
      formula: "=1+1",
      target: "A1",
      expected: { type: "number", value: 2 },
      observations: [],
    }),
    formula_canary({
      id: "canary.date.serial-60",
      area: "formula",
      dialect: "excel",
      category: "boundary",
      family: add.family,
      kind: "formula",
      subject: add.subject,
      source: date_source,
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle:
          "Excel's 1900 date system counts the fictional 29 February 1900 as serial 60, and the formatter shows it as that day.",
      },
      tolerance: { kind: "exact" },
      inputs: [],
      formula: "=60+0",
      numberFormat: "yyyy-mm-dd",
      target: "B1",
      expected: { type: "number", value: 60, displayedText: "1900-02-29" },
      observations: [],
    }),
    formula_canary({
      id: "canary.if.lazy-error-branch",
      area: "formula",
      dialect: "shared",
      category: "error",
      family: if_function.family,
      kind: "formula",
      subject: if_function.subject,
      source: open_formula_source("6.15.4 IF"),
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "IF does not evaluate the unselected division-by-zero branch.",
      },
      tolerance: { kind: "exact" },
      inputs: [],
      formula: "=IF(FALSE,1/0,7)",
      target: "A1",
      expected: { type: "number", value: 7 },
      observations: [],
    }),
    formula_canary({
      id: "canary.criteria.wildcard",
      area: "formula",
      dialect: "shared",
      category: "range-array",
      family: countif.family,
      kind: "formula",
      subject: countif.subject,
      source: open_formula_source("6.10.9 COUNTIF"),
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "Only alpha in the independently supplied range matches the a* wildcard.",
      },
      tolerance: { kind: "exact" },
      inputs: [
        { cell: "A1", value: "alpha" },
        { cell: "A2", value: "beta" },
      ],
      formula: '=COUNTIF(A1:A2,"a*")',
      target: "B1",
      expected: { type: "number", value: 1 },
      observations: [],
    }),
    formula_canary({
      id: "canary.lookup.not-found",
      area: "formula",
      dialect: "shared",
      category: "error",
      family: vlookup.family,
      kind: "formula",
      subject: vlookup.subject,
      source: open_formula_source("6.14.12 VLOOKUP"),
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "An exact lookup for z in the independently supplied a/b table has no match.",
      },
      tolerance: { kind: "exact" },
      inputs: [
        { cell: "A1", value: "a" },
        { cell: "B1", value: 1 },
        { cell: "A2", value: "b" },
        { cell: "B2", value: 2 },
      ],
      formula: '=VLOOKUP("z",A1:B2,2,FALSE)',
      target: "C1",
      expected: { type: "error", error: "#N/A" },
      observations: [],
    }),
    formula_canary({
      id: "canary.spill.obstruction",
      area: "formula",
      dialect: "shared",
      category: "range-array",
      family: filter.family,
      kind: "formula",
      subject: filter.subject,
      source: filter.source,
      evidence: {
        kind: "property",
        basis: "property-invariant",
        oracle: "A pre-existing C2 literal blocks the selected two-row spill rooted at C1.",
      },
      tolerance: { kind: "exact" },
      inputs: [
        { cell: "A1", value: 1 },
        { cell: "A2", value: 2 },
        { cell: "B1", value: true },
        { cell: "B2", value: true },
        { cell: "C2", value: "blocker" },
      ],
      formula: "=FILTER(A1:A2,B1:B2)",
      target: "C1",
      expected: { type: "error", error: "#SPILL!" },
      observations: [],
    }),
    formula_canary({
      id: "canary.workbook.roundtrip",
      area: "workbook",
      feature: "workbook-canary",
      dialect: "shared",
      category: "mutation",
      family: "workbook-state",
      kind: "workbook",
      source: document_source("Part 1, 18.2 workbook and worksheet identity"),
      evidence: {
        kind: "property",
        basis: "property-invariant",
        oracle: "One create and one set operation yield one visible Canary sheet containing A1=2.",
      },
      tolerance: { kind: "exact" },
      operations: [
        { op: "create-sheet", name: "Canary" },
        { op: "set", cell: "A1", value: 2 },
      ],
      expected: {
        type: "workbook",
        value: {
          activeSheet: "Canary",
          sheetCount: 1,
          sheets: [{ name: "Canary", visibility: "visible", cells: { A1: 2 } }],
        },
      },
      observations: [],
    }),
  ];
}

/** Classic circular references that converge under iterative calculation. */
function circular_reference_cases(inventory: FormulaInventory): ConformanceCase[] {
  const subjects = new Map(
    supportedInventorySubjects(inventory).map((entry) => [
      `${entry.subject.kind}:${entry.subject.name}`,
      entry,
    ]),
  );
  const subject = (kind: FormulaSubject["kind"], name: string): InventorySubject => {
    const value = subjects.get(`${kind}:${name}`);
    if (!value) throw new Error(`Subject ${kind}:${name} is absent from the typed inventory`);
    return value;
  };
  const add = subject("operator", "add");
  const if_function = subject("function", "IF");
  const circular_source = source_with_checksum({
    title: "Remove or allow a circular reference in Excel",
    section: "Change the number of times Excel iterates formulas",
    url: "https://support.microsoft.com/en-us/office/remove-or-allow-a-circular-reference-in-excel-8540bd0f-6e97-4483-bcf7-1b49cd50d123",
    license: SPEC_LICENSE,
    authorship: "spec-derived",
  });
  // A tight maximum change leaves every converged result within the case
  // tolerance, however many recalculations a producer runs before reading.
  const iterative = { iterate: true, maxIterations: 100, maxChange: 1e-9 } as const;
  const multiply = subject("operator", "multiply");
  return [
    finalized_case({
      id: "formula.iterative.running-total",
      area: "formula",
      dialect: "shared",
      category: "normal",
      family: if_function.family,
      kind: "formula",
      subject: if_function.subject,
      source: circular_source,
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle:
          "A self-referencing running total adds one per iteration and stops adding at 100. It reaches 100 within the configured 100 iterations.",
      },
      tolerance: { kind: "exact" },
      inputs: [],
      formula: "=IF(A1<100,A1+1,A1)",
      target: "A1",
      calculation: iterative,
      expected: { type: "number", value: 100 },
      observations: [],
    }),
    finalized_case({
      id: "formula.iterative.fixed-point",
      area: "formula",
      dialect: "shared",
      category: "normal",
      family: add.family,
      kind: "formula",
      subject: add.subject,
      source: circular_source,
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "Iterating x = x/2 + 1 from any start converges to its fixed point 2.",
      },
      tolerance: { kind: "absolute", value: 1e-6 },
      inputs: [],
      formula: "=A1/2+1",
      target: "A1",
      calculation: iterative,
      expected: { type: "number", value: 2, tolerance: { kind: "absolute", value: 1e-6 } },
      observations: [],
    }),
    finalized_case({
      id: "formula.iterative.interest-on-balance",
      area: "formula",
      dialect: "shared",
      category: "normal",
      family: multiply.family,
      kind: "formula",
      subject: multiply.subject,
      source: circular_source,
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle:
          "Interest charged on a balance that includes it, i = r(p + i), has the closed form i = rp / (1 - r) = 100 / 0.9.",
      },
      tolerance: { kind: "absolute", value: 1e-6 },
      inputs: [
        { cell: "A1", value: 1000 },
        { cell: "B1", value: 0.1 },
      ],
      formula: "=B1*(A1+C1)",
      target: "C1",
      calculation: iterative,
      expected: {
        type: "number",
        value: 100 / 0.9,
        tolerance: { kind: "absolute", value: 1e-6 },
      },
      observations: [],
    }),
    finalized_case({
      id: "formula.iterative.newton-square-root",
      area: "formula",
      dialect: "shared",
      category: "normal",
      family: if_function.family,
      kind: "formula",
      subject: if_function.subject,
      source: circular_source,
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle:
          "Newton steps x - (x^2 - 2) / 2x on the cell's own value converge to the square root of 2.",
      },
      tolerance: { kind: "absolute", value: 1e-9 },
      inputs: [],
      formula: "=IF(A1=0,1,A1-(A1^2-2)/(2*A1))",
      target: "A1",
      calculation: iterative,
      expected: {
        type: "number",
        value: Math.SQRT2,
        tolerance: { kind: "absolute", value: 1e-9 },
      },
      observations: [],
    }),
  ];
}

/** The number format cases both formatters' tests read. */
const NUMBER_FORMAT_CASES_URL = new URL(
  "../../test/fixtures/number-format-cases.json",
  import.meta.url,
);

/**
 * TEXT with the shared number format cases only Excel settles: those whose
 * note starts with "unsure", which no Excel capture has confirmed, and those
 * whose note starts with "Excel 365", which the Excel check
 * fraction-text-formats confirmed.
 */
function number_format_cases(inventory: FormulaInventory): ConformanceCase[] {
  const text = supportedInventorySubjects(inventory).find(
    (entry) => entry.subject.kind === "function" && entry.subject.name === "TEXT",
  );
  if (!text) throw new Error("Subject function:TEXT is absent from the typed inventory");
  const source = source_with_checksum({
    title: "Number format codes",
    section: "Display decimal places and significant digits; Include a text entry",
    url: "https://support.microsoft.com/en-us/office/number-format-codes-5026bbd6-04bc-48cd-bf33-80f18b4eae68",
    license: SPEC_LICENSE,
    authorship: "spec-derived",
  });
  const fixture = JSON.parse(readFileSync(NUMBER_FORMAT_CASES_URL, "utf8")) as {
    cases: [value: number, code: string, shown: string, note: string][];
  };
  return fixture.cases
    .filter(([, , , note]) => /^(unsure|Excel 365): /.test(note))
    .map(([value, code, shown, note]) =>
      finalized_case({
        id: `formula.text-format.${sha256([value, code]).slice(0, 12)}`,
        area: "formula",
        dialect: "excel",
        category: "normal",
        family: text.family,
        kind: "formula",
        subject: text.subject,
        source,
        evidence: {
          kind: "property",
          basis: "documented-semantics",
          oracle: `TEXT(${value}, "${code}") is "${shown}"; ${note}.`,
        },
        tolerance: { kind: "exact" },
        inputs: [],
        formula: `=TEXT(${value},"${code.replaceAll('"', '""')}")`,
        target: "A1",
        expected: { type: "string", value: shown },
        observations: [],
      }),
    );
}

/** Edge and adversarial inputs to the functions most likely to differ from Excel in the last digits. */
const EXCEL_PRECISION_CASES_URL = new URL(
  "../../test/conformance/excel-precision-cases.json",
  import.meta.url,
);

/**
 * One recorded check: Excel's exact result and, where Sheetwrite's is not
 * the same, Sheetwrite's and the key of the reason in `reasons`.
 */
interface ExcelPrecisionRow {
  readonly subject: FormulaSubject;
  readonly formula: string;
  readonly inputs: FormulaInputs;
  readonly excel: ConformanceResult;
  readonly sheetwrite?: ConformanceResult;
  readonly reason?: string;
}

function excel_precision_expectation(
  { excel, sheetwrite }: ExcelPrecisionRow,
  reason: string | undefined,
): Pick<ConformanceCase, "expected" | "tolerance" | "knownDivergence"> | undefined {
  if (sheetwrite === undefined) return { expected: excel, tolerance: { kind: "exact" } };
  if (
    excel.type === "number" &&
    sheetwrite.type === "number" &&
    ulpDistance(excel.value, sheetwrite.value) <= CLOSE_ULPS
  ) {
    const tolerance = { kind: "ulp", value: CLOSE_ULPS } as const;
    return { expected: { ...excel, tolerance }, tolerance };
  }
  if (reason === undefined) return undefined;
  return {
    expected: sheetwrite,
    tolerance: { kind: "exact" },
    knownDivergence: { reason, producers: ["excel-desktop"], alternate: excel },
  };
}

/**
 * Checks whose expectation is Excel's own exact result, recorded from the
 * file Excel saved. A result within `CLOSE_ULPS` units in the last place of
 * Excel's passes with that tolerance; a farther one expects Sheetwrite's
 * result and declares Excel's as a known difference with its reason.
 */
function excel_precision_cases(inventory: FormulaInventory): ConformanceCase[] {
  const subjects = new Map(
    supportedInventorySubjects(inventory).map((entry) => [
      `${entry.subject.kind}:${entry.subject.name}`,
      entry,
    ]),
  );
  const fixture = JSON.parse(readFileSync(EXCEL_PRECISION_CASES_URL, "utf8")) as {
    reasons: Readonly<Record<string, string>>;
    cases: readonly ExcelPrecisionRow[];
  };
  return fixture.cases.map((row) => {
    const subject = subjects.get(`${row.subject.kind}:${row.subject.name}`);
    if (!subject) throw new Error(`Subject ${row.subject.kind}:${row.subject.name} is absent`);
    const id = `formula.excel-precision.${row.subject.name.toLowerCase().replaceAll(".", "-")}.${sha256([row.formula, row.inputs]).slice(0, 12)}`;
    const expectation = excel_precision_expectation(
      row,
      row.reason === undefined ? undefined : fixture.reasons[row.reason],
    );
    if (expectation === undefined) {
      throw new Error(`${id}: Sheetwrite's result differs from Excel's without a known reason`);
    }
    return finalized_case({
      id,
      area: "formula",
      dialect: "excel",
      category: "normal",
      family: subject.family,
      kind: "formula",
      subject: subject.subject,
      source: subject.source,
      // A pinned observation would make the generated checks invalid without
      // the captures beside them; the capture still records the same result.
      evidence: {
        kind: "property",
        basis: "documented-semantics",
        oracle: "Excel desktop's own result for this input, read from the file it saved.",
      },
      inputs: row.inputs,
      formula: row.formula,
      target: "E1",
      ...expectation,
      observations: [],
    });
  });
}

export function supportedNamesChecksum(inventory: FormulaInventory): string {
  const names = supportedInventorySubjects(inventory)
    .map(({ subject }) => `${subject.kind}:${subject.name}`)
    .sort();
  return sha256(names);
}

export function generateConformanceEvidence(inventory: FormulaInventory): {
  corpus: ConformanceCorpus;
  manifest: ConformanceManifest;
} {
  const canaries = canary_cases(inventory);
  const formula_canaries = canaries.filter((entry) => entry.area === "formula").length;
  const workbook_canaries = canaries.filter((entry) => entry.area === "workbook").length;
  const circular = circular_reference_cases(inventory);
  const number_formats = number_format_cases(inventory);
  const excel_precision = excel_precision_cases(inventory);
  const generated_formulas = generated_formula_cases(
    inventory,
    REQUIRED_COUNTS.formula - formula_canaries - circular.length - number_formats.length,
  );
  const mutations = generated_mutation_cases(REQUIRED_COUNTS.mutation);
  const workbooks = generated_workbook_cases(REQUIRED_COUNTS.workbook - workbook_canaries);
  const corpus: ConformanceCorpus = {
    protocol: 1,
    license: "MIT; original vectors derived independently from cited public specifications",
    cases: [
      ...canaries,
      ...circular,
      ...number_formats,
      ...excel_precision,
      ...generated_formulas,
      ...mutations,
      ...workbooks,
    ],
  };
  const operation_shapes = corpus.cases
    .filter((entry) => entry.area === "mutation" || entry.area === "workbook")
    .map((entry) => ({
      id: entry.id,
      operations: (entry.operations ?? []).map((operation) => String(operation.op)),
    }));
  const feature_counts: Record<string, number> = {};
  for (const shape of operation_shapes) {
    for (const feature of shape.operations) {
      feature_counts[feature] = (feature_counts[feature] ?? 0) + 1;
    }
  }
  const sorted_feature_counts = Object.fromEntries(
    Object.entries(feature_counts).sort(([left], [right]) =>
      left < right ? -1 : left > right ? 1 : 0,
    ),
  );
  // The corpus's checksum covers each case's encoding again: encode each once.
  const known = new Map<unknown, string>();
  const case_json = corpus.cases.map((entry) => {
    const json = canonicalJson(entry);
    known.set(entry, json);
    return json;
  });
  const manifest: ConformanceManifest = {
    protocol: 1,
    generator: "sheetwrite.conformance.original-evidence",
    generatorVersion: 1,
    corpusPath: CORPUS_PATH,
    corpusSha256: sha256(canonicalJson(corpus, known)),
    inventoryPath: INVENTORY_PATH,
    inventorySha256: sha256(inventory),
    supportedNamesSha256: supportedNamesChecksum(inventory),
    categoriesSha256: sha256([...REQUIRED_CATEGORIES].sort()),
    operationShapesSha256: sha256(operation_shapes),
    featureCounts: sorted_feature_counts,
    caseSha256: case_json.map((json) => sha256(json)),
    counts: {
      formula: corpus.cases.filter((entry) => entry.area === "formula").length,
      mutation: corpus.cases.filter((entry) => entry.area === "mutation").length,
      workbook: corpus.cases.filter((entry) => entry.area === "workbook").length,
      localCanary: corpus.cases.filter((entry) => entry.localCanary === true).length,
      supportedFunctions: inventory.functions.length,
      supportedOperators: inventory.operators.length,
    },
    minimums: REQUIRED_COUNTS,
  };
  return { corpus, manifest };
}

/** The compatibility test set probes every function the inventory lists. */
export async function readFormulaInventory(path = INVENTORY_PATH): Promise<FormulaInventory> {
  return JSON.parse(await readFile(path, "utf8")) as FormulaInventory;
}

/**
 * The compatibility test set and its manifest, generated from the inventory.
 * Neither is committed: the generator spreads the formula cases across every
 * supported function, so committing them made function pull requests conflict.
 */
export async function generatedConformanceEvidence(
  inventoryPath = INVENTORY_PATH,
): Promise<{ corpus: ConformanceCorpus; manifest: ConformanceManifest }> {
  return generateConformanceEvidence(await readFormulaInventory(inventoryPath));
}
