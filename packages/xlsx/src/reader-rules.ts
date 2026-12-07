import type {
  CellScalar,
  CellStyle,
  ConditionalDatePeriod,
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIconSetName,
  ConditionalIconThreshold,
  ConditionalOperand,
  ConditionalThreshold,
  DataValidationComparison,
  DataValidationCondition,
  DataValidationOperand,
  DataValidationRule,
  Range,
  ValidationErrorStyle,
} from "@sheetwrite/core";
import {
  conditionalPredicateProblem,
  iconSetSize,
  isVisualPredicate,
  mapPredicateFormulas,
  MAX_CONDITIONAL_FORMAT_AREAS,
  MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH,
  MAX_CONDITIONAL_FORMAT_RULES,
  MAX_VALIDATION_FORMULA_LENGTH,
} from "@sheetwrite/core/codec";
import { formulaContainsExternalReference } from "@sheetwrite/core/external-links";

import type { ParsedValidation } from "./reader-types.js";
import { parseRange } from "./reader-values.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import { ParsedStyles } from "./styles.js";
import {
  decodeXstring,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
} from "./xml.js";

export function parseValidation(
  element: XmlElement,
  context: XlsxCodecContext,
  sheet: string,
  date1904: boolean,
): ParsedValidation[] {
  const type = xmlAttribute(element, "type") ?? "none";
  const ranges = (xmlAttribute(element, "sqref") ?? "").trim().split(/\s+/).filter(Boolean);
  const formula1 = xmlChild(element, "formula1")?.text;
  const formula2 = xmlChild(element, "formula2")?.text;
  // Snapshot validation refuses a formula longer than Excel's limit, which
  // would fail the whole import, so such a rule is dropped instead.
  let formula_too_long = false;
  const formula_text = (formula: string): string => {
    const text = `=${decodeXstring(formula)}`;
    if (text.length > MAX_VALIDATION_FORMULA_LENGTH) formula_too_long = true;
    return text;
  };
  let condition: DataValidationCondition | undefined;
  if (type === "none") {
    condition = { kind: "any" };
  } else if (type === "list" && formula1 !== undefined) {
    condition =
      formula1.startsWith('"') && formula1.endsWith('"')
        ? { kind: "list", values: quoted_list_values(formula1.slice(1, -1)) }
        : { kind: "list", source: formula_text(formula1) };
  } else if (type === "custom" && formula1 !== undefined) {
    condition = { kind: "custom", formula: formula_text(formula1) };
  } else if (
    type === "decimal" ||
    type === "whole" ||
    type === "date" ||
    type === "time" ||
    type === "textLength"
  ) {
    const serial_shift = type === "date" && date1904 ? DATE_1904_OFFSET : 0;
    const operand = (formula: string | undefined): DataValidationOperand | undefined => {
      if (formula === undefined) return undefined;
      const number = Number(formula);
      return formula.trim() !== "" && Number.isFinite(number)
        ? number + serial_shift
        : formula_text(formula);
    };
    const operator = xmlAttribute(element, "operator") ?? "between";
    const comparison = validation_comparison(operator, operand(formula1), operand(formula2));
    if (!comparison) {
      emitWarning(context, {
        code: "validation-loss",
        message: `Excel validation operator ${operator} could not be represented without broadening and was dropped`,
        sheet,
      });
      return [];
    }
    const operands = "value" in comparison ? [comparison.value] : [comparison.min, comparison.max];
    if (
      type === "textLength" &&
      operands.some(
        (value) => typeof value === "number" && !(Number.isSafeInteger(value) && value >= 0),
      )
    ) {
      emitWarning(context, {
        code: "validation-loss",
        message: "Non-integer or negative text-length validation was dropped",
        sheet,
      });
      return [];
    }
    const bounds = comparison_bounds(comparison);
    condition =
      type === "date" || type === "time" || type === "textLength"
        ? { kind: type, ...bounds }
        : { kind: "number", ...bounds, ...(type === "whole" ? { integer: true } : {}) };
  }
  if (formula_too_long) {
    emitWarning(context, {
      code: "validation-loss",
      message: `Excel validation formula exceeds ${MAX_VALIDATION_FORMULA_LENGTH} characters and was dropped`,
      sheet,
    });
    return [];
  }
  if (!condition || ranges.length === 0) {
    emitWarning(context, {
      code: "validation-loss",
      message: `Excel validation type ${type} was dropped`,
      sheet,
    });
    return [];
  }
  const show_error = xmlBoolean(xmlAttribute(element, "showErrorMessage"));
  const style_attribute = xmlAttribute(element, "errorStyle");
  const error_style: ValidationErrorStyle =
    style_attribute === "warning" || style_attribute === "information" ? style_attribute : "stop";
  const policy: DataValidationRule["policy"] = !show_error
    ? "allow"
    : error_style === "stop"
      ? "reject"
      : "warn";
  // A rule keeps only the style its policy does not imply: information for
  // `warn`, and the style Excel remembers while the alert is off.
  const implied_style = policy === "warn" ? "warning" : "stop";
  const help_text = validation_text(element, "error", 255, context, sheet);
  const error_title = validation_text(element, "errorTitle", 32, context, sheet);
  const input_title = validation_text(element, "promptTitle", 32, context, sheet);
  const input_message = validation_text(element, "prompt", 255, context, sheet);
  const show_input_message = xmlAttribute(element, "showInputMessage");
  const fields = {
    policy,
    ...(type === "list" && xmlBoolean(xmlAttribute(element, "showDropDown"))
      ? { inCellDropdown: false }
      : {}),
    ...(error_style === implied_style ? {} : { errorStyle: error_style }),
    ...(show_input_message !== undefined && !xmlBoolean(show_input_message)
      ? { showInputMessage: false }
      : {}),
    ...(help_text === undefined ? {} : { helpText: help_text }),
    ...(error_title === undefined ? {} : { errorTitle: error_title }),
    ...(input_title === undefined ? {} : { inputTitle: input_title }),
    ...(input_message === undefined ? {} : { inputMessage: input_message }),
  };
  return ranges.map((range_text) => {
    const range = parseRange(range_text);
    return {
      range: { start: { row: range.r0, col: range.c0 }, end: { row: range.r1, col: range.c1 } },
      condition: structuredClone(condition),
      ...fields,
      allowBlank: xmlBoolean(xmlAttribute(element, "allowBlank")),
    };
  });
}

/** Days from 1900-01-00 to 1904-01-01: a 1904 workbook's serial plus this is a 1900 serial. */
const DATE_1904_OFFSET = 1462;

/** The items of a typed list, the text between the quotes of `"North,South"`. */
function quoted_list_values(body: string): CellScalar[] {
  const values: CellScalar[] = [];
  let value = "";
  for (let index = 0; index <= body.length; index++) {
    const character = body[index];
    if (character === '"' && body[index + 1] === '"') {
      value += '"';
      index += 1;
    } else if (character === "," || index === body.length) {
      const decoded = decodeXstring(value);
      values.push(decoded === "TRUE" ? true : decoded === "FALSE" ? false : decoded);
      value = "";
    } else {
      value += character ?? "";
    }
  }
  return values;
}

const SINGLE_OPERATORS = new Set([
  "equal",
  "notEqual",
  "greaterThan",
  "lessThan",
  "greaterThanOrEqual",
  "lessThanOrEqual",
] as const);

function is_single_operator(
  operator: string,
): operator is Extract<DataValidationComparison, { value: unknown }>["operator"] {
  return (SINGLE_OPERATORS as ReadonlySet<string>).has(operator);
}

/** Excel's operator and operands as a comparison; undefined when they make none. */
function validation_comparison(
  operator: string,
  first: DataValidationOperand | undefined,
  second: DataValidationOperand | undefined,
): DataValidationComparison | undefined {
  if (operator === "between" || operator === "notBetween") {
    if (first === undefined || second === undefined) return undefined;
    if (typeof first === "number" && typeof second === "number" && first > second) {
      return undefined;
    }
    return { operator, min: first, max: second };
  }
  return is_single_operator(operator) && first !== undefined
    ? { operator, value: first }
    : undefined;
}

/**
 * A comparison as the condition keeps it: number bounds that an inclusive
 * minimum and maximum say exactly stay `min` and `max`; the rest, and every
 * formula bound, stay a `comparison`.
 */
function comparison_bounds(
  comparison: DataValidationComparison,
): { min?: number; max?: number } | { comparison: DataValidationComparison } {
  if ("value" in comparison) {
    const { operator, value } = comparison;
    if (typeof value !== "number") return { comparison };
    if (operator === "equal") return { min: value, max: value };
    if (operator === "greaterThanOrEqual") return { min: value };
    if (operator === "lessThanOrEqual") return { max: value };
    return { comparison };
  }
  const { operator, min, max } = comparison;
  return operator === "between" && typeof min === "number" && typeof max === "number"
    ? { min, max }
    : { comparison };
}

/** A validation title or message attribute; one longer than Excel allows is dropped with a warning. */
function validation_text(
  element: XmlElement,
  attribute: "error" | "errorTitle" | "prompt" | "promptTitle",
  max_length: number,
  context: XlsxCodecContext,
  sheet: string,
): string | undefined {
  const raw = xmlAttribute(element, attribute);
  if (!raw) return undefined;
  const text = decodeXstring(raw);
  if (Array.from(text).length <= max_length) return text;
  emitWarning(context, {
    code: "validation-loss",
    message: `Excel validation ${attribute} exceeded ${max_length} characters and was dropped`,
    sheet,
  });
  return undefined;
}

function conditional_scalar(formula: string | undefined): CellScalar | undefined {
  if (formula === undefined) return undefined;
  const value = formula.trim();
  if (/^TRUE$/i.test(value)) return true;
  if (/^FALSE$/i.test(value)) return false;
  if (value.startsWith('"') && value.endsWith('"')) {
    return decodeXstring(value.slice(1, -1).replaceAll('""', '"'));
  }
  const numeric = Number(value);
  return Number.isFinite(numeric) ? numeric : undefined;
}

/** Excel 2010's worksheet extension that holds its x14 conditional formats. */
const X14_CONDITIONAL_FORMATS_URI = "{78C0D931-6437-407d-A8EE-F0AAD7539E65}";
/** Excel 2010's rule extension that names a rule's x14 counterpart. */
const X14_RULE_ID_URI = "{B025F937-C7B1-47D3-B67F-A62EFF666E3E}";

/** The schema's `cfvo` types by their Sheetwrite names. */
const THRESHOLD_TYPES: Readonly<Record<string, ConditionalThreshold["type"]>> = {
  num: "number",
  percent: "percent",
  percentile: "percentile",
  min: "min",
  max: "max",
  formula: "formula",
  autoMin: "autoMin",
  autoMax: "autoMax",
};

/** Excel's `operator` values of a cellIs rule that compare with one operand. */
const SINGLE_COMPARISONS = new Set([
  "equal",
  "notEqual",
  "greaterThan",
  "lessThan",
  "greaterThanOrEqual",
  "lessThanOrEqual",
]);

/** A number as written, or other formula text with an `=` before it. */
function conditional_operand(text: string | undefined): ConditionalOperand | undefined {
  const trimmed = text === undefined ? "" : decodeXstring(text.trim());
  if (trimmed === "") return undefined;
  const number = Number(trimmed);
  return Number.isFinite(number) ? number : `=${trimmed}`;
}

/**
 * A `cfvo`, of the main schema (value in `val`) or x14 (value in an `xm:f`
 * child); undefined when its type is unknown or a type that needs a value
 * has none.
 */
function conditional_threshold(element: XmlElement): ConditionalIconThreshold | undefined {
  const type = THRESHOLD_TYPES[xmlAttribute(element, "type") ?? ""];
  if (!type) return undefined;
  const value = conditional_operand(xmlAttribute(element, "val") ?? xmlChild(element, "f")?.text);
  const fixed = type === "min" || type === "max" || type === "autoMin" || type === "autoMax";
  if (!fixed && value === undefined) return undefined;
  const gte = xmlAttribute(element, "gte");
  return {
    type,
    ...(fixed ? {} : { value }),
    ...(gte !== undefined && !xmlBoolean(gte) ? { operator: ">" as const } : {}),
  };
}

/** Where the reader finds a sheet's conditional formats and resolves their colours. */
interface ConditionalSource {
  readonly styles: ParsedStyles;
  readonly context: XlsxCodecContext;
  /** The worksheet part, which colour warnings name. */
  readonly part: string;
}

function color_scale(
  element: XmlElement,
  source: ConditionalSource,
): ConditionalFormatPredicate | undefined {
  const scale = xmlChild(element, "colorScale");
  if (!scale) return undefined;
  const colors = xmlChildren(scale, "color");
  const points = xmlChildren(scale, "cfvo").map((cfvo, index) => {
    const threshold = conditional_threshold(cfvo);
    const color = source.styles.colorOf(colors[index], source.context, source.part);
    return threshold && color ? { type: threshold.type, value: threshold.value, color } : undefined;
  });
  if (!points.every((point) => point !== undefined)) return undefined;
  return {
    kind: "colorScale",
    points: points.map(({ value, ...point }) =>
      value === undefined ? point : { ...point, value },
    ),
  };
}

/**
 * A data bar from its main `dataBar` and, where Excel 2010 wrote one, its
 * x14 counterpart, which holds the negative bars, axis, border and lengths.
 * Without x14, the bar is Excel 2007's: 10 % to 90 % of the cell, no axis.
 */
function data_bar(
  element: XmlElement,
  extension: XmlElement | undefined,
  source: ConditionalSource,
): ConditionalFormatPredicate | undefined {
  const main = xmlChild(element, "dataBar");
  const x14 = extension === undefined ? undefined : xmlChild(extension, "dataBar");
  const bar = x14 ?? main;
  if (!bar) return undefined;
  const [min, max] = xmlChildren(bar, "cfvo").map(conditional_threshold);
  const color_of = (name: string): string | undefined => {
    const color_element = xmlChild(bar, name) ?? (main ? xmlChild(main, name) : undefined);
    return color_element
      ? source.styles.colorOf(color_element, source.context, source.part)
      : undefined;
  };
  const color = color_of("color") ?? color_of("fillColor");
  if (!min || !max || !color) return undefined;

  const attribute = (name: string): string | undefined => xmlAttribute(bar, name);
  const show_value = main ? xmlAttribute(main, "showValue") : attribute("showValue");
  const with_border = x14 !== undefined && xmlBoolean(attribute("border"));
  const border = with_border ? color_of("borderColor") : undefined;
  const negative =
    x14 && xmlBoolean(attribute("negativeBarColorSameAsPositive"))
      ? color
      : color_of("negativeFillColor");
  const negative_border_same = attribute("negativeBarBorderColorSameAsPositive");
  const negative_border = !with_border
    ? undefined
    : negative_border_same === undefined || xmlBoolean(negative_border_same)
      ? border
      : color_of("negativeBorderColor");
  const axis_color = color_of("axisColor");
  const axis = attribute("axisPosition");
  const direction = attribute("direction");
  const gradient = attribute("gradient");
  return {
    kind: "dataBar",
    min: { type: min.type, ...(min.value === undefined ? {} : { value: min.value }) },
    max: { type: max.type, ...(max.value === undefined ? {} : { value: max.value }) },
    color,
    minLength: Number(attribute("minLength") ?? 10),
    maxLength: Number(attribute("maxLength") ?? 90),
    ...(gradient !== undefined && !xmlBoolean(gradient) ? { gradient: false } : {}),
    ...(border ? { borderColor: border } : {}),
    ...(negative ? { negativeColor: negative } : {}),
    ...(negative_border ? { negativeBorderColor: negative_border } : {}),
    ...(axis_color ? { axisColor: axis_color } : {}),
    ...(x14 === undefined
      ? { axisPosition: "none" as const }
      : axis === "middle" || axis === "none"
        ? { axisPosition: axis }
        : {}),
    ...(direction === "leftToRight" || direction === "rightToLeft" ? { direction } : {}),
    ...(show_value !== undefined && !xmlBoolean(show_value) ? { showValue: false } : {}),
  };
}

/** An icon set from its x14 form where Excel wrote one, which alone holds custom icons and x14 sets. */
function icon_set(
  element: XmlElement,
  extension: XmlElement | undefined,
): ConditionalFormatPredicate | undefined {
  const set =
    (extension === undefined ? undefined : xmlChild(extension, "iconSet")) ??
    xmlChild(element, "iconSet");
  if (!set) return undefined;
  const icons = xmlAttribute(set, "iconSet") ?? "3TrafficLights1";
  if (iconSetSize(icons) === undefined) return undefined;
  const thresholds = xmlChildren(set, "cfvo").map(conditional_threshold);
  if (!thresholds.every((threshold) => threshold !== undefined)) return undefined;
  const custom = xmlBoolean(xmlAttribute(set, "custom"))
    ? xmlChildren(set, "cfIcon").map((icon) => {
        const name = xmlAttribute(icon, "iconSet") ?? "";
        return name === "NoIcons" || iconSetSize(name) === undefined
          ? null
          : { set: name as ConditionalIconSetName, index: Number(xmlAttribute(icon, "iconId")) };
      })
    : undefined;
  return {
    kind: "iconSet",
    icons: icons as ConditionalIconSetName,
    thresholds,
    ...(xmlBoolean(xmlAttribute(set, "reverse")) ? { reverse: true } : {}),
    ...(xmlAttribute(set, "showValue") !== undefined && !xmlBoolean(xmlAttribute(set, "showValue"))
      ? { showValue: false }
      : {}),
    ...(custom ? { customIcons: custom } : {}),
  };
}

/** A cellIs rule: Sheetwrite's own comparisons where they say the same, else a `compare`. */
function cell_is(element: XmlElement): ConditionalFormatPredicate | undefined {
  const operator = xmlAttribute(element, "operator") ?? "";
  const formulas = xmlChildren(element, "formula").map((formula) => formula.text);
  const value = conditional_scalar(
    formulas[0] === undefined ? undefined : decodeXstring(formulas[0].trim()),
  );
  if (value !== undefined && value !== null) {
    if (operator === "greaterThan" && typeof value === "number")
      return { kind: "greaterThan", value };
    if (operator === "lessThan" && typeof value === "number") return { kind: "lessThan", value };
    if (operator === "equal") return { kind: "equal", value };
  }
  const first = conditional_operand(formulas[0]);
  const second = conditional_operand(formulas[1]);
  if (first === undefined) return undefined;
  if (operator === "between" || operator === "notBetween") {
    return second === undefined
      ? undefined
      : { kind: "compare", operator, min: first, max: second };
  }
  return SINGLE_COMPARISONS.has(operator)
    ? {
        kind: "compare",
        operator: operator as Extract<
          ConditionalFormatPredicate,
          { value: unknown; kind: "compare" }
        >["operator"],
        value: first,
      }
    : undefined;
}

/** A rule type that tests only its cell's value, or reads its whole range. */
function value_predicate(
  element: XmlElement,
  type: string,
): ConditionalFormatPredicate | undefined {
  const raw_formula = xmlChild(element, "formula")?.text;
  const formula = raw_formula === undefined ? undefined : decodeXstring(raw_formula.trim());
  const text = xmlAttribute(element, "text");
  const decoded_text = text === undefined ? undefined : decodeXstring(text);
  switch (type) {
    case "cellIs":
      return cell_is(element);
    case "containsBlanks":
      return { kind: "equal", value: null };
    case "notContainsBlanks":
      return { kind: "noBlanks" };
    case "containsErrors":
      return { kind: "errors" };
    case "notContainsErrors":
      return { kind: "noErrors" };
    case "containsText":
      return decoded_text === undefined ? undefined : { kind: "contains", text: decoded_text };
    case "notContainsText":
    case "beginsWith":
    case "endsWith":
      return decoded_text === undefined
        ? undefined
        : {
            kind: "text",
            operator: type === "notContainsText" ? "notContains" : type,
            text: decoded_text,
          };
    case "timePeriod":
      return {
        kind: "date",
        period: xmlAttribute(element, "timePeriod") as ConditionalDatePeriod,
      };
    case "top10":
      return {
        kind: "top",
        rank: Number(xmlAttribute(element, "rank")),
        ...(xmlBoolean(xmlAttribute(element, "percent")) ? { percent: true } : {}),
        ...(xmlBoolean(xmlAttribute(element, "bottom")) ? { bottom: true } : {}),
      };
    case "aboveAverage": {
      const above = xmlAttribute(element, "aboveAverage");
      const deviations = Number(xmlAttribute(element, "stdDev") ?? 0);
      return {
        kind: "average",
        ...(above !== undefined && !xmlBoolean(above) ? { below: true } : {}),
        ...(xmlBoolean(xmlAttribute(element, "equalAverage")) ? { orEqual: true } : {}),
        ...(deviations > 0 ? { stdDev: deviations } : {}),
      };
    }
    case "duplicateValues":
      return { kind: "duplicates" };
    case "uniqueValues":
      return { kind: "unique" };
    case "expression": {
      if (!formula) return undefined;
      const match = /^ISNUMBER\(FIND\("((?:[^"]|"")*)",[^)]+\)\)$/i.exec(formula);
      const found = match?.[1];
      return found !== undefined
        ? { kind: "contains", text: decodeXstring(found.replaceAll('""', '"')), matchCase: true }
        : { kind: "formula", source: formula.startsWith("=") ? formula : `=${formula}` };
    }
    default:
      return undefined;
  }
}

/** The x14 rules of a worksheet's extension list, with the areas each covers. */
function x14_rules(root: XmlElement): { rule: XmlElement; ranges: string[] }[] {
  const extension = xmlChildren(xmlChild(root, "extLst") ?? root, "ext").find(
    (candidate) => xmlAttribute(candidate, "uri") === X14_CONDITIONAL_FORMATS_URI,
  );
  const collections = extension
    ? xmlChildren(
        xmlChild(extension, "conditionalFormattings") ?? extension,
        "conditionalFormatting",
      )
    : [];
  return collections.flatMap((collection) => {
    const ranges = (xmlChild(collection, "sqref")?.text ?? "").trim().split(/\s+/).filter(Boolean);
    return xmlChildren(collection, "cfRule").map((rule) => ({ rule, ranges }));
  });
}

/** The id of a main rule's x14 counterpart, if it names one. */
function x14_id(element: XmlElement): string | undefined {
  const extension = xmlChildren(xmlChild(element, "extLst") ?? element, "ext").find(
    (candidate) => xmlAttribute(candidate, "uri") === X14_RULE_ID_URI,
  );
  return extension ? xmlChild(extension, "id")?.text.trim() : undefined;
}

/**
 * The worksheet's conditional formats in priority order, Excel 2010's x14
 * extensions joined to the rules they extend. Rules Sheetwrite cannot
 * represent are dropped with a `format-loss` warning.
 */
export function parseConditionalFormats(
  root: XmlElement,
  styles: ParsedStyles,
  sheet: string,
  context: XlsxCodecContext,
  part: string,
): ConditionalFormatRule[] {
  const source: ConditionalSource = { styles, context, part };
  const parsed: { priority: number; order: number; rule: ConditionalFormatRule }[] = [];
  let source_order = 0;
  const dropped = (message: string): void =>
    emitWarning(context, { code: "format-loss", message, sheet });
  const extensions = x14_rules(root);
  const by_id = new Map(
    extensions.flatMap(({ rule }) => {
      const id = xmlAttribute(rule, "id");
      return id === undefined ? [] : [[id, rule] as const];
    }),
  );
  const joined = new Set<XmlElement>();
  const add = (element: XmlElement, ranges: readonly string[], extension?: XmlElement): void => {
    const order = source_order++;
    const type = xmlAttribute(element, "type") ?? "(missing)";
    const raw_priority = xmlAttribute(element, "priority");
    const priority = raw_priority === undefined ? Number.MAX_SAFE_INTEGER : Number(raw_priority);
    if (!Number.isSafeInteger(priority) || priority < 0) {
      dropped("Excel conditional-format rule has an invalid priority and was dropped");
      return;
    }
    const when =
      type === "colorScale"
        ? color_scale(element, source)
        : type === "dataBar"
          ? data_bar(element, extension, source)
          : type === "iconSet"
            ? icon_set(element, extension)
            : value_predicate(element, type);
    if (
      !when ||
      ranges.length === 0 ||
      conditionalPredicateProblem(when as unknown as Record<string, unknown>) !== undefined
    ) {
      dropped(`Excel conditional-format rule type ${type} is unsupported and was dropped`);
      return;
    }
    if (ranges.length > MAX_CONDITIONAL_FORMAT_AREAS) {
      dropped(
        `Excel conditional-format rule covers more than ${MAX_CONDITIONAL_FORMAT_AREAS} areas and was dropped`,
      );
      return;
    }
    const formulas: string[] = [];
    mapPredicateFormulas(when, (formula) => {
      formulas.push(formula);
      return formula;
    });
    if (formulas.some((formula) => formula.length > MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH)) {
      dropped(
        `Excel conditional-format formula exceeds ${MAX_CONDITIONAL_FORMAT_FORMULA_LENGTH} characters and was dropped`,
      );
      return;
    }
    if (formulas.some((formula) => formulaContainsExternalReference(formula))) {
      dropped("External-data conditional-format formula was dropped");
      return;
    }
    const raw_dxf = xmlAttribute(element, "dxfId");
    const differential =
      raw_dxf !== undefined && /^\d+$/.test(raw_dxf)
        ? styles.differentialAt(Number(raw_dxf))
        : undefined;
    if (raw_dxf !== undefined && !differential) {
      dropped(
        `Excel conditional-format rule type ${type} has an invalid differential style and was dropped`,
      );
      return;
    }
    const style: CellStyle = isVisualPredicate(when) ? {} : (differential ?? {});
    const stop_if_true =
      !isVisualPredicate(when) && xmlBoolean(xmlAttribute(element, "stopIfTrue"));
    // One rule over every area of `sqref`, as Excel keeps it: its formulas
    // are written for the first area's top-left cell.
    const [first, ...rest] = ranges.map((range_text): Range => {
      const range = parseRange(range_text);
      return {
        sheet,
        start: { row: range.r0, col: range.c0 },
        end: { row: range.r1, col: range.c1 },
      };
    });
    parsed.push({
      priority,
      order,
      rule: {
        range: first!,
        ...(rest.length > 0 ? { ranges: rest } : {}),
        when,
        style,
        ...(stop_if_true ? { stopIfTrue: true } : {}),
      },
    });
  };

  for (const collection of xmlChildren(root, "conditionalFormatting")) {
    const ranges = (xmlAttribute(collection, "sqref") ?? "").trim().split(/\s+/).filter(Boolean);
    for (const element of xmlChildren(collection, "cfRule")) {
      const id = x14_id(element);
      const extension = id === undefined ? undefined : by_id.get(id);
      if (extension) joined.add(extension);
      add(element, ranges, extension);
    }
  }
  // Excel writes some rules only in x14: icon sets with x14 icons, and
  // rules that read other sheets.
  for (const { rule, ranges } of extensions) {
    if (joined.has(rule)) continue;
    add(rule, ranges, rule);
  }

  parsed.sort((left, right) => left.priority - right.priority || left.order - right.order);
  if (parsed.length > MAX_CONDITIONAL_FORMAT_RULES) {
    dropped(
      `Excel conditional-format rule limit ${MAX_CONDITIONAL_FORMAT_RULES} was exceeded; later rules were dropped`,
    );
    parsed.length = MAX_CONDITIONAL_FORMAT_RULES;
  }
  return parsed.map((entry) => entry.rule);
}

/** Whether `root` has a conditional format, in the main schema or the x14 extension. */
export function hasConditionalFormats(root: XmlElement): boolean {
  return xmlChildren(root, "conditionalFormatting").length > 0 || x14_rules(root).length > 0;
}
