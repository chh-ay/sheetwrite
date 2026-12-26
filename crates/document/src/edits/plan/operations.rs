//! A paste that calculates with the cells it meets, by the rules of Excel's Paste Special.

use sheetwrite_base::CellPos;

use super::copies::PastedCell;
use super::{invalid, not_possible, Planner};
use crate::edits::cell_input::CellInput;
use crate::edits::copied_parts::CopyOperation;
use crate::edits::edit::EditAction;
use crate::edits::problems::not_loaded_problem;
use crate::edits::target::{Refusal, Target};
use crate::edits::validation::number_text;
use crate::edits::workbook::Operands;

/// The cell that the paste meets. Texts, booleans and errors stay as they are.
enum Met {
    Number(f64),
    Formula(String),
}

impl Met {
    /// As the left side of a formula.
    fn text(&self) -> String {
        match self {
            Self::Number(number) => number_text(*number),
            Self::Formula(text) => in_brackets(text),
        }
    }
}

const fn sign(operation: CopyOperation) -> char {
    match operation {
        CopyOperation::Add => '+',
        CopyOperation::Subtract => '-',
        CopyOperation::Multiply => '*',
        CopyOperation::Divide => '/',
    }
}

fn in_brackets(formula: &str) -> String {
    format!("({})", formula.strip_prefix('=').unwrap_or(formula))
}

impl Planner<'_> {
    /// What the cells hold after the operation, without those that keep their content.
    pub(super) fn combined<'p, 'b>(
        &mut self,
        target: &Target<'_>,
        operation: CopyOperation,
        pasted: Vec<PastedCell<'p>>,
        before_at: &dyn Fn(CellPos) -> Option<CellInput<'b>>,
    ) -> Result<Vec<PastedCell<'p>>, Refusal> {
        let sign = sign(operation);
        let mut changed = Vec::new();
        let mut met_by_numbers = Vec::new();
        let mut operands = Vec::new();

        for PastedCell { at, input } in pasted {
            let before = before_at(at)
                .ok_or_else(|| Box::new(not_loaded_problem(target.reference(target.area))))?;
            let met = match before {
                CellInput::Blank if input == CellInput::Blank => continue,
                CellInput::Blank => Met::Number(0.0),
                CellInput::Number(number) => Met::Number(number),
                CellInput::Formula(text) => Met::Formula(text.into_owned()),
                CellInput::Text(_) | CellInput::Bool(_) | CellInput::Error(_) => continue,
            };

            if let CellInput::Formula(text) = &input {
                let joined = format!("={}{sign}{}", met.text(), in_brackets(text));
                changed.push(self.joined_formula(target, at, joined)?);
                continue;
            }

            operands.push(Operands {
                left: match met {
                    Met::Number(number) => Some(number),
                    Met::Formula(_) => None,
                },
                right: input,
            });
            met_by_numbers.push((at, met));
        }

        let results = self
            .workbook
            .calculated(operation, &operands)
            .ok_or_else(|| not_possible(EditAction::CopyCells))?;
        for ((at, met), result) in met_by_numbers.into_iter().zip(results) {
            let Some(input) = result else { continue };
            changed.push(match (&met, &input) {
                (Met::Formula(_), CellInput::Number(number)) => {
                    let joined = format!("={}{sign}{}", met.text(), number_text(*number));
                    self.joined_formula(target, at, joined)?
                }
                _ => PastedCell { at, input },
            });
        }

        Ok(changed)
    }

    fn joined_formula<'p>(
        &mut self,
        target: &Target<'_>,
        at: CellPos,
        text: String,
    ) -> Result<PastedCell<'p>, Refusal> {
        self.count_formula_bytes(target, text.len())?;
        let input = CellInput::Formula(text.into());
        if let Some(reason) = input.fault() {
            let place = target.reference(sheetwrite_base::Area::new(at, at));
            let message = format!("The formula for {place} {reason}.");
            return Err(invalid(message, "Paste onto shorter formulas.", &place));
        }

        Ok(PastedCell { at, input })
    }
}
