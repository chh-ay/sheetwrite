// The formulas Excel defines its cell-value, text, blank, error and date
// rules by, which the engine evaluates them as and XLSX export writes beside
// them. Loaded on demand through `conditionalFormulas` in
// conditional-paint-loader.ts; the XLSX codec imports it directly.

import { cellA1 } from "./a1.js";
import type {
  ConditionalDatePeriod,
  ConditionalFormatPredicate,
  ConditionalOperand,
} from "./types/cell.js";

/** A formula operand without its `=`, in brackets so it binds as one value; a number as written. */
function operand_text(value: ConditionalOperand): string {
  return typeof value === "number" ? String(value) : `(${value.slice(1)})`;
}

const COMPARISONS = {
  equal: "=",
  notEqual: "<>",
  greaterThan: ">",
  lessThan: "<",
  greaterThanOrEqual: ">=",
  lessThanOrEqual: "<=",
} as const;

/**
 * Excel's formula for each "A Date Occurring" period, with `{0}` for the
 * cell: the formula Excel writes beside a `timePeriod` rule.
 */
const DATE_PERIOD_FORMULAS: Readonly<Record<ConditionalDatePeriod, string>> = {
  today: "FLOOR({0},1)=TODAY()",
  yesterday: "FLOOR({0},1)=TODAY()-1",
  tomorrow: "FLOOR({0},1)=TODAY()+1",
  last7Days: "AND(TODAY()-FLOOR({0},1)<=6,FLOOR({0},1)<=TODAY())",
  lastWeek:
    "AND(TODAY()-ROUNDDOWN({0},0)>=(WEEKDAY(TODAY())),TODAY()-ROUNDDOWN({0},0)<(WEEKDAY(TODAY())+7))",
  thisWeek:
    "AND(TODAY()-ROUNDDOWN({0},0)<=WEEKDAY(TODAY())-1,ROUNDDOWN({0},0)-TODAY()<=7-WEEKDAY(TODAY()))",
  nextWeek:
    "AND(ROUNDDOWN({0},0)-TODAY()>(7-WEEKDAY(TODAY())),ROUNDDOWN({0},0)-TODAY()<(15-WEEKDAY(TODAY())))",
  lastMonth: "AND(MONTH({0})=MONTH(EDATE(TODAY(),0-1)),YEAR({0})=YEAR(EDATE(TODAY(),0-1)))",
  thisMonth: "AND(MONTH({0})=MONTH(TODAY()),YEAR({0})=YEAR(TODAY()))",
  nextMonth: "AND(MONTH({0})=MONTH(EDATE(TODAY(),0+1)),YEAR({0})=YEAR(EDATE(TODAY(),0+1)))",
};

/**
 * The formula, with its `=`, that decides `when` for the rule's top-left cell
 * at `row` and `col`, as Excel defines the rule and writes it beside the
 * rule in a file. Undefined for rules that are not a formula of their cell:
 * the value predicates the engine tests directly, and the rules that read
 * their whole range.
 */
export function predicateFormula(
  when: ConditionalFormatPredicate,
  row: number,
  col: number,
): string | undefined {
  const cell = cellA1(row, col);
  switch (when.kind) {
    case "formula":
      return when.source;
    case "compare": {
      if ("value" in when)
        return `=${cell}${COMPARISONS[when.operator]}${operand_text(when.value)}`;
      const [low, high] = [operand_text(when.min), operand_text(when.max)];
      const inside = `OR(AND(${cell}>=${low},${cell}<=${high}),AND(${cell}>=${high},${cell}<=${low}))`;
      return when.operator === "between" ? `=${inside}` : `=NOT(${inside})`;
    }
    case "text": {
      const text = `"${when.text.replaceAll('"', '""')}"`;
      if (when.operator === "notContains") return `=ISERROR(SEARCH(${text},${cell}))`;
      if (when.operator === "beginsWith") return `=LEFT(${cell},LEN(${text}))=${text}`;
      return `=RIGHT(${cell},LEN(${text}))=${text}`;
    }
    case "noBlanks":
      return `=LEN(TRIM(${cell}))>0`;
    case "errors":
      return `=ISERROR(${cell})`;
    case "noErrors":
      return `=NOT(ISERROR(${cell}))`;
    case "date":
      return `=${DATE_PERIOD_FORMULAS[when.period].replaceAll("{0}", cell)}`;
    default:
      return undefined;
  }
}
