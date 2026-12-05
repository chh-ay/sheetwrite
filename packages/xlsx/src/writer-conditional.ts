// A worksheet's conditional formats as SpreadsheetML: `<conditionalFormatting>`
// elements in the sheet, and the Excel 2010 (x14) extension that carries
// what the 2006 schema has no room for: negative data bars, axes, borders,
// bar lengths, and the x14 and custom icon sets.

import type {
  ConditionalFormatPredicate,
  ConditionalFormatRule,
  ConditionalIconThreshold,
  ConditionalOperand,
  ConditionalThreshold,
  SheetSnapshot,
} from "@sheetwrite/core";
import {
  cellA1,
  isVisualPredicate,
  mapPredicateFormulas,
  predicateFormula,
  ruleAreas,
} from "@sheetwrite/core/codec";

import { areaA1 } from "./cell-reference.js";
import { ruleFormulaSpelling } from "./formula.js";
import { emitWarning, type XlsxCodecContext } from "./resources.js";
import type { StylesRegistry } from "./styles.js";
import { encodeXstring, escapeXml } from "./xml.js";

const X14_NS = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XM_NS = "http://schemas.microsoft.com/office/excel/2006/main";
/** The worksheet extension that holds x14 conditional formats. */
const X14_CONDITIONAL_FORMATS_URI = "{78C0D931-6437-407d-A8EE-F0AAD7539E65}";
/** The rule extension that names a rule's x14 counterpart. */
const X14_RULE_ID_URI = "{B025F937-C7B1-47D3-B67F-A62EFF666E3E}";

/** Icon sets the 2006 schema does not list; Excel writes them only in x14. */
const X14_ONLY_ICON_SETS = new Set(["3Stars", "3Triangles", "5Boxes"]);

const THRESHOLD_TYPES: Readonly<Record<ConditionalThreshold["type"], string>> = {
  min: "min",
  max: "max",
  autoMin: "autoMin",
  autoMax: "autoMax",
  number: "num",
  percent: "percent",
  percentile: "percentile",
  formula: "formula",
};

/** A sheet's conditional formats: the sheet's elements, and its x14 extension's `<ext>`. */
export interface ConditionalFormatsXml {
  readonly sheet: string;
  /** Empty when no rule needs x14. */
  readonly extension: string;
}

function formula_text(formula: string): string {
  return escapeXml(encodeXstring(formula.startsWith("=") ? formula.slice(1) : formula));
}

function operand_text(value: ConditionalOperand): string {
  return typeof value === "number" ? String(value) : formula_text(value);
}

function argb(color: string): string {
  return `FF${color.slice(1).toUpperCase()}`;
}

/** A `cfvo` of the 2006 schema, which has no automatic minimum or maximum. */
function main_threshold(threshold: ConditionalIconThreshold): string {
  const type =
    threshold.type === "autoMin" ? "min" : threshold.type === "autoMax" ? "max" : threshold.type;
  const value = threshold.value === undefined ? "" : ` val="${operand_text(threshold.value)}"`;
  const gte = threshold.operator === ">" ? ' gte="0"' : "";
  return `<cfvo type="${THRESHOLD_TYPES[type]}"${value}${gte}/>`;
}

function x14_threshold(threshold: ConditionalIconThreshold): string {
  const gte = threshold.operator === ">" ? ' gte="0"' : "";
  const type = `type="${THRESHOLD_TYPES[threshold.type]}"${gte}`;
  return threshold.value === undefined
    ? `<x14:cfvo ${type}/>`
    : `<x14:cfvo ${type}><xm:f>${operand_text(threshold.value)}</xm:f></x14:cfvo>`;
}

type DataBar = Extract<ConditionalFormatPredicate, { kind: "dataBar" }>;
type IconSet = Extract<ConditionalFormatPredicate, { kind: "iconSet" }>;

/** The x14 form of a data bar, with what the 2006 schema leaves out. */
function x14_data_bar(bar: DataBar): string {
  const attributes = [
    `minLength="${bar.minLength ?? 0}"`,
    `maxLength="${bar.maxLength ?? 100}"`,
    ...(bar.borderColor ? ['border="1"'] : []),
    ...(bar.gradient === false ? ['gradient="0"'] : []),
    ...(bar.direction ? [`direction="${bar.direction}"`] : []),
    'negativeBarColorSameAsPositive="0"',
    ...(bar.borderColor && bar.negativeBorderColor !== bar.borderColor
      ? ['negativeBarBorderColorSameAsPositive="0"']
      : []),
    `axisPosition="${bar.axisPosition ?? "automatic"}"`,
  ];
  const negative_border =
    bar.borderColor && bar.negativeBorderColor && bar.negativeBorderColor !== bar.borderColor
      ? `<x14:negativeBorderColor rgb="${argb(bar.negativeBorderColor)}"/>`
      : "";
  return (
    `<x14:dataBar ${attributes.join(" ")}>${x14_threshold(bar.min)}${x14_threshold(bar.max)}` +
    (bar.borderColor ? `<x14:borderColor rgb="${argb(bar.borderColor)}"/>` : "") +
    `<x14:negativeFillColor rgb="${argb(bar.negativeColor ?? "#FF0000")}"/>${negative_border}` +
    `<x14:axisColor rgb="${argb(bar.axisColor ?? "#000000")}"/></x14:dataBar>`
  );
}

function icon_attributes(set: IconSet): string {
  return (
    `iconSet="${set.icons}"` +
    (set.customIcons ? ' custom="1"' : "") +
    (set.showValue === false ? ' showValue="0"' : "") +
    (set.reverse ? ' reverse="1"' : "")
  );
}

function x14_icon_set(set: IconSet): string {
  const icons = (set.customIcons ?? []).map((icon) =>
    icon === null
      ? '<x14:cfIcon iconSet="NoIcons" iconId="0"/>'
      : `<x14:cfIcon iconSet="${icon.set}" iconId="${icon.index}"/>`,
  );
  return `<x14:iconSet ${icon_attributes(set)}>${set.thresholds.map(x14_threshold).join("")}${icons.join("")}</x14:iconSet>`;
}

/** The `type` and its attributes and children for a rule that the 2006 schema states alone. */
function main_rule(
  when: ConditionalFormatPredicate,
  anchor: { row: number; col: number },
): { type: string; attributes?: string; body: string } | null {
  const formula = predicateFormula(when, anchor.row, anchor.col);
  const formula_element =
    formula === undefined ? "" : `<formula>${formula_text(formula)}</formula>`;
  switch (when.kind) {
    case "formula":
      return { type: "expression", body: formula_element };
    case "contains": {
      const text = when.text.replaceAll('"', '""');
      const cell = cellA1(anchor.row, anchor.col);
      if (when.matchCase) {
        return {
          type: "expression",
          body: `<formula>ISNUMBER(FIND("${escapeXml(encodeXstring(text))}",${cell}))</formula>`,
        };
      }
      return {
        type: "containsText",
        attributes: ` operator="containsText" text="${escapeXml(encodeXstring(when.text))}"`,
        body: `<formula>NOT(ISERROR(SEARCH("${escapeXml(encodeXstring(text))}",${cell})))</formula>`,
      };
    }
    case "equal":
    case "greaterThan":
    case "lessThan": {
      if (when.value === null) {
        const cell = cellA1(anchor.row, anchor.col);
        return { type: "containsBlanks", body: `<formula>LEN(TRIM(${cell}))=0</formula>` };
      }
      const value = when.value;
      const literal =
        typeof value === "boolean"
          ? value
            ? "TRUE"
            : "FALSE"
          : typeof value === "number"
            ? Number.isFinite(value)
              ? String(value)
              : null
            : `"${escapeXml(encodeXstring(value).replaceAll('"', '""'))}"`;
      if (literal === null) return null;
      return {
        type: "cellIs",
        attributes: ` operator="${when.kind}"`,
        body: `<formula>${literal}</formula>`,
      };
    }
    case "compare": {
      const operands = "value" in when ? [when.value] : [when.min, when.max];
      return {
        type: "cellIs",
        attributes: ` operator="${when.operator}"`,
        body: operands.map((operand) => `<formula>${operand_text(operand)}</formula>`).join(""),
      };
    }
    case "text": {
      const type = when.operator === "notContains" ? "notContainsText" : when.operator;
      return {
        type,
        attributes: ` operator="${when.operator}" text="${escapeXml(encodeXstring(when.text))}"`,
        body: formula_element,
      };
    }
    case "noBlanks":
      return { type: "notContainsBlanks", body: formula_element };
    case "errors":
      return { type: "containsErrors", body: formula_element };
    case "noErrors":
      return { type: "notContainsErrors", body: formula_element };
    case "date":
      return {
        type: "timePeriod",
        attributes: ` timePeriod="${when.period}"`,
        body: formula_element,
      };
    case "top":
      return {
        type: "top10",
        attributes:
          (when.percent ? ' percent="1"' : "") +
          (when.bottom ? ' bottom="1"' : "") +
          ` rank="${when.rank}"`,
        body: "",
      };
    case "average":
      return {
        type: "aboveAverage",
        attributes:
          (when.below ? ' aboveAverage="0"' : "") +
          (when.orEqual ? ' equalAverage="1"' : "") +
          (when.stdDev ? ` stdDev="${when.stdDev}"` : ""),
        body: "",
      };
    case "duplicates":
      return { type: "duplicateValues", body: "" };
    case "unique":
      return { type: "uniqueValues", body: "" };
    case "colorScale":
      return {
        type: "colorScale",
        body: `<colorScale>${when.points.map(main_threshold).join("")}${when.points.map((point) => `<color rgb="${argb(point.color)}"/>`).join("")}</colorScale>`,
      };
    case "dataBar":
      return {
        type: "dataBar",
        body: `<dataBar${when.showValue === false ? ' showValue="0"' : ""}>${main_threshold(when.min)}${main_threshold(when.max)}<color rgb="${argb(when.color)}"/></dataBar>`,
      };
    case "iconSet":
      return {
        type: "iconSet",
        body: `<iconSet ${icon_attributes(when)}>${when.thresholds.map(main_threshold).join("")}</iconSet>`,
      };
  }
}

/** A stable GUID for the x14 counterpart of rule `index` on sheet `sheet_number`. */
function rule_guid(sheet_number: number, index: number): string {
  const sheet = sheet_number.toString(16).toUpperCase().padStart(4, "0");
  const rule = index.toString(16).toUpperCase().padStart(8, "0");
  return `{5357C0F0-0000-4000-8000-${sheet}${rule}}`;
}

/**
 * Each rule of `sheet` as its native record, in array order as priority. A
 * rule's style becomes a differential style; colour scales, data bars and
 * icon sets draw themselves and take none. A rule the schema cannot state
 * stays in Sheetwrite metadata, with a `format-loss` warning.
 */
export function conditionalFormatsXml(
  sheet: SheetSnapshot,
  styles: StylesRegistry,
  context: XlsxCodecContext,
  sheetNumber: number,
): ConditionalFormatsXml {
  const main: string[] = [];
  const extension: string[] = [];
  for (const [index, rule] of (sheet.conditionalFormats ?? []).entries()) {
    const priority = index + 1;
    // Excel's Applies to: every area, first the one the formulas are written for.
    const range = ruleAreas(rule).map(areaA1).join(" ");
    // The file spelling of each formula (`_xlfn.` and the like); references
    // stay written for the first area's top-left, as Excel writes them.
    const when = mapPredicateFormulas(rule.when, (formula) =>
      ruleFormulaSpelling(context.formulas, formula),
    );
    const id = rule_guid(sheetNumber, index);
    const x14_rule = x14_rule_xml(when, priority, id);
    if (x14_rule && when.kind === "iconSet") {
      extension.push(x14_formatting(x14_rule, range));
      continue;
    }
    const encoded = main_rule_xml({ ...rule, when }, priority, styles, x14_rule ? id : undefined);
    if (encoded === null) {
      emitWarning(context, {
        code: "format-loss",
        message:
          "A conditional format with a value SpreadsheetML cannot state remains in Sheetwrite metadata",
        sheet: sheet.name,
      });
      continue;
    }
    main.push(`<conditionalFormatting sqref="${range}">${encoded}</conditionalFormatting>`);
    if (x14_rule) extension.push(x14_formatting(x14_rule, range));
  }
  return {
    sheet: main.join(""),
    extension:
      extension.length === 0
        ? ""
        : `<ext uri="${X14_CONDITIONAL_FORMATS_URI}" xmlns:x14="${X14_NS}"><x14:conditionalFormattings>${extension.join("")}</x14:conditionalFormattings></ext>`,
  };
}

/**
 * The x14 rule of a data bar, or of an icon set that only x14 can state (an
 * x14 set or custom icons); null for every other rule.
 */
function x14_rule_xml(
  when: ConditionalFormatPredicate,
  priority: number,
  id: string,
): string | null {
  if (when.kind === "dataBar") {
    return `<x14:cfRule type="dataBar" id="${id}">${x14_data_bar(when)}</x14:cfRule>`;
  }
  if (when.kind === "iconSet" && (X14_ONLY_ICON_SETS.has(when.icons) || when.customIcons)) {
    return `<x14:cfRule type="iconSet" priority="${priority}" id="${id}">${x14_icon_set(when)}</x14:cfRule>`;
  }
  return null;
}

function x14_formatting(rule: string, range: string): string {
  return `<x14:conditionalFormatting xmlns:xm="${XM_NS}">${rule}<xm:sqref>${range}</xm:sqref></x14:conditionalFormatting>`;
}

function main_rule_xml(
  rule: ConditionalFormatRule,
  priority: number,
  styles: StylesRegistry,
  x14_id: string | undefined,
): string | null {
  const start = {
    row: Math.min(rule.range.start.row, rule.range.end.row),
    col: Math.min(rule.range.start.col, rule.range.end.col),
  };
  const parts = main_rule(rule.when, start);
  if (parts === null) return null;
  const visual = isVisualPredicate(rule.when);
  const dxf = visual ? "" : ` dxfId="${styles.registerDifferential(rule.style)}"`;
  const stop = !visual && rule.stopIfTrue ? ' stopIfTrue="1"' : "";
  const link =
    x14_id === undefined
      ? ""
      : `<extLst><ext uri="${X14_RULE_ID_URI}" xmlns:x14="${X14_NS}"><x14:id>${x14_id}</x14:id></ext></extLst>`;
  return `<cfRule type="${parts.type}"${dxf} priority="${priority}"${stop}${parts.attributes ?? ""}>${parts.body}${link}</cfRule>`;
}
