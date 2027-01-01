//! Makes conditional formats ready for testing cells. This code loads with the objects.

use std::rc::Rc;

use sheetwrite_base::{Area, CellPos};
use sheetwrite_document::{
    A1Reference, Bounds, CellState, ConditionalFormat, DocumentObject, FormatCondition,
    OnDemandObject, RelativePeriod, RuleComparison, RuleOperand, TextCondition, TextTest,
    Threshold,
};

use super::rules::{Constants, FormatRule, PointValue, ScalePoint, Test};
use super::{conditional_formula, same_across_row, FormulaRule};
use crate::calc::{Ast, CmpOp};
use crate::eval::SearchedText;
use crate::sheet_handle::SheetHandle;
use crate::store::CellStore;
use crate::types::Value;

/// The rules in the order in which they win.
#[inline(never)]
pub(super) fn format_rules_family(
    store: &CellStore,
    sheet: SheetHandle,
    objects: &[&DocumentObject],
) -> Rc<[FormatRule]> {
    let mut formats: Vec<_> = objects
        .iter()
        .filter_map(|object| conditional_format(object))
        .collect();
    // Of two with one priority, the smaller id comes first already.
    formats.sort_by_key(|format| format.priority.get());

    formats
        .into_iter()
        .map(|format| FormatRule::new(store, sheet, format))
        .collect()
}

fn conditional_format(object: &DocumentObject) -> Option<&ConditionalFormat> {
    if let OnDemandObject::ConditionalFormat(format) = object.on_demand()? {
        Some(format)
    } else {
        None
    }
}

impl FormatRule {
    fn new(store: &CellStore, sheet: SheetHandle, format: &ConditionalFormat) -> Self {
        let areas = format.areas.as_slice().to_vec();
        let first_cell = areas.first().map_or(CellPos::A1, |area| area.first());
        let at_first = Area::new(first_cell, first_cell);
        let bounds = areas.iter().copied().fold(at_first, Area::joined_with);

        let read = ReadFormulas {
            store,
            sheet,
            cell: A1Reference::new(None, at_first).to_string(),
        };
        let test = read.test(&format.condition);
        let is_same_across_row =
            matches!(&test, Test::Formula(formula) if same_across_row(&formula.ast));

        Self {
            areas,
            bounds,
            first_cell,
            test,
            stops_others: format.stops_others,
            is_same_across_row,
        }
    }
}

/// Makes the test of a format whose first cell is `cell`.
struct ReadFormulas<'s> {
    store: &'s CellStore,
    sheet: SheetHandle,
    cell: String,
}

impl ReadFormulas<'_> {
    fn test(&self, condition: &FormatCondition) -> Test {
        match condition {
            FormatCondition::Formula(formula) => Test::Formula(self.formula(formula.as_str())),
            FormatCondition::CellValue(comparison) => {
                if let Some(constants) = self.constants(comparison) {
                    return Test::CellValue(constants);
                }
                Test::Formula(self.formula(&comparison_formula(&self.cell, comparison)))
            }
            FormatCondition::Text(text) => self.text(text),

            FormatCondition::Is(CellState::Duplicate) => Test::Duplicate,
            FormatCondition::Is(CellState::Unique) => Test::Unique,
            FormatCondition::Is(CellState::Blank) => self.own_cell("=LEN(TRIM({0}))=0"),
            // Excel writes LEN(TRIM(A1))>0 for it into a file, but it colors errors, too.
            FormatCondition::Is(CellState::NotBlank) => {
                self.own_cell("=IFERROR(LEN(TRIM({0}))>0,TRUE)")
            }
            FormatCondition::Is(CellState::Error) => self.own_cell("=ISERROR({0})"),
            FormatCondition::Is(CellState::NotError) => self.own_cell("=NOT(ISERROR({0}))"),
            FormatCondition::Date(period) => self.own_cell(period_formula(*period)),
            FormatCondition::Top(top) => Test::Top(*top),
            FormatCondition::Average(average) => Test::Average(average.clone()),

            FormatCondition::ColorScale(scale) => {
                let points = scale.as_slice().iter();
                self.scale(points.map(|point| &point.threshold))
            }
            FormatCondition::DataBar(data_bar) => {
                self.scale([&data_bar.start, &data_bar.end].into_iter())
            }
            FormatCondition::IconSet(icons) => {
                self.scale(icons.bands().iter().map(|band| &band.threshold))
            }
        }
    }

    fn text(&self, condition: &TextCondition) -> Test {
        let as_formula = || Test::Formula(self.formula(&text_formula(&self.cell, condition)));
        match condition.test {
            // What SEARCH refuses to look for is an error in the formula, too.
            TextTest::Contains => SearchedText::new(&condition.text, condition.matches_case)
                .map_or_else(|_| as_formula(), Test::Contains),
            TextTest::NotContains | TextTest::BeginsWith | TextTest::EndsWith => as_formula(),
        }
    }

    /// `None` when it compares with something that has to be calculated.
    fn constants(&self, compared: &RuleComparison) -> Option<Constants> {
        let one = |op, operand| Some(Constants::One(op, self.constant(operand)?));
        let bounds =
            |range: &Bounds| Some([self.constant(&range.least)?, self.constant(&range.most)?]);

        match compared {
            RuleComparison::Equal(value) => one(CmpOp::Eq, value),
            RuleComparison::NotEqual(value) => one(CmpOp::Ne, value),
            RuleComparison::Less(value) => one(CmpOp::Lt, value),
            RuleComparison::LessOrEqual(value) => one(CmpOp::Le, value),
            RuleComparison::Greater(value) => one(CmpOp::Gt, value),
            RuleComparison::GreaterOrEqual(value) => one(CmpOp::Ge, value),
            RuleComparison::Between(range) => bounds(range).map(Constants::Between),
            RuleComparison::NotBetween(range) => bounds(range).map(Constants::NotBetween),
        }
    }

    fn constant(&self, operand: &RuleOperand) -> Option<Value> {
        let formula = match operand {
            RuleOperand::Number(number) => return Some(Value::Number(number.get())),
            RuleOperand::Formula(formula) => formula,
        };

        let ast = self.ast(formula.as_str());
        if let Ast::Num(number) = ast {
            Some(Value::Number(number))
        } else if let Ast::Str(text) = ast {
            Some(Value::Text(text))
        } else if let Ast::Bool(flag) = ast {
            Some(Value::Bool(flag))
        } else {
            None
        }
    }

    /// `{0}` stands for the cell.
    fn own_cell(&self, formula: &str) -> Test {
        Test::Formula(self.formula(&formula.replace("{0}", &self.cell)))
    }

    /// One that can't be read never holds.
    fn formula(&self, source: &str) -> FormulaRule {
        FormulaRule::from_ast(self.ast(source))
    }

    fn ast(&self, source: &str) -> Ast {
        conditional_formula(self.store, source, self.sheet).unwrap_or(Ast::InvalidRef)
    }

    fn scale<'t>(&self, thresholds: impl Iterator<Item = &'t Threshold>) -> Test {
        let value = |operand: &RuleOperand| match operand {
            RuleOperand::Number(number) => PointValue::Number(number.get()),
            RuleOperand::Formula(formula) => PointValue::Formula(self.ast(formula.as_str())),
        };
        let points = thresholds.map(|threshold| match threshold {
            Threshold::End(end) => ScalePoint::End(*end),
            Threshold::Number(number) => ScalePoint::Value(value(number)),
            Threshold::Percent(percent) => ScalePoint::Percent(value(percent)),
            Threshold::Percentile(percent) => ScalePoint::Percentile(value(percent)),
            Threshold::Formula(formula) => {
                ScalePoint::Value(PointValue::Formula(self.ast(formula.as_str())))
            }
        });

        Test::Scale(points.collect())
    }
}

fn comparison_formula(cell: &str, comparison: &RuleComparison) -> String {
    let compared =
        |operator: &str, value: &RuleOperand| format!("={cell}{operator}{}", operand_text(value));
    // The bounds can come in either order.
    let is_inside = |range: &Bounds| {
        let (least, most) = (operand_text(&range.least), operand_text(&range.most));
        format!("OR(AND({cell}>={least},{cell}<={most}),AND({cell}>={most},{cell}<={least}))")
    };

    match comparison {
        RuleComparison::Equal(value) => compared("=", value),
        RuleComparison::NotEqual(value) => compared("<>", value),
        RuleComparison::Less(value) => compared("<", value),
        RuleComparison::LessOrEqual(value) => compared("<=", value),
        RuleComparison::Greater(value) => compared(">", value),
        RuleComparison::GreaterOrEqual(value) => compared(">=", value),
        RuleComparison::Between(range) => format!("={}", is_inside(range)),
        RuleComparison::NotBetween(range) => {
            format!("=NOT({})", is_inside(range))
        }
    }
}

/// In brackets, so that a formula counts as one value.
fn operand_text(operand: &RuleOperand) -> String {
    match operand {
        RuleOperand::Number(number) => number.get().to_string(),
        RuleOperand::Formula(formula) => {
            let text = formula.as_str();
            format!("({})", text.strip_prefix('=').unwrap_or(text))
        }
    }
}

fn text_formula(cell: &str, condition: &TextCondition) -> String {
    let text = format!("\"{}\"", condition.text.replace('"', "\"\""));
    let search = if condition.matches_case {
        "FIND"
    } else {
        "SEARCH"
    };
    let same = |part: &str| {
        if condition.matches_case {
            format!("=EXACT({part}({cell},LEN({text})),{text})")
        } else {
            format!("={part}({cell},LEN({text}))={text}")
        }
    };

    match condition.test {
        TextTest::Contains => format!("=NOT(ISERROR({search}({text},{cell})))"),
        TextTest::NotContains => format!("=ISERROR({search}({text},{cell}))"),
        TextTest::BeginsWith => same("LEFT"),
        TextTest::EndsWith => same("RIGHT"),
    }
}

/// As Excel writes them beside such a rule in a file, with `{0}` for the cell.
const fn period_formula(period: RelativePeriod) -> &'static str {
    match period {
        RelativePeriod::Today => "=FLOOR({0},1)=TODAY()",
        RelativePeriod::Yesterday => "=FLOOR({0},1)=TODAY()-1",
        RelativePeriod::Tomorrow => "=FLOOR({0},1)=TODAY()+1",
        RelativePeriod::LastSevenDays => {
            "=AND(TODAY()-FLOOR({0},1)<=6,FLOOR({0},1)<=TODAY())"
        }
        RelativePeriod::LastWeek => {
            "=AND(TODAY()-ROUNDDOWN({0},0)>=(WEEKDAY(TODAY())),TODAY()-ROUNDDOWN({0},0)<(WEEKDAY(TODAY())+7))"
        }
        RelativePeriod::ThisWeek => {
            "=AND(TODAY()-ROUNDDOWN({0},0)<=WEEKDAY(TODAY())-1,ROUNDDOWN({0},0)-TODAY()<=7-WEEKDAY(TODAY()))"
        }
        RelativePeriod::NextWeek => {
            "=AND(ROUNDDOWN({0},0)-TODAY()>(7-WEEKDAY(TODAY())),ROUNDDOWN({0},0)-TODAY()<(15-WEEKDAY(TODAY())))"
        }
        RelativePeriod::LastMonth => {
            "=AND(MONTH({0})=MONTH(EDATE(TODAY(),0-1)),YEAR({0})=YEAR(EDATE(TODAY(),0-1)))"
        }
        RelativePeriod::ThisMonth => {
            "=AND(MONTH({0})=MONTH(TODAY()),YEAR({0})=YEAR(TODAY()))"
        }
        RelativePeriod::NextMonth => {
            "=AND(MONTH({0})=MONTH(EDATE(TODAY(),0+1)),YEAR({0})=YEAR(EDATE(TODAY(),0+1)))"
        }
    }
}
