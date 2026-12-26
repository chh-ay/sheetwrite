//! Why the results of a workbook could be wrong here. It is decided from the file and the text of
//! its formulas, before anything is calculated: a result that looks fine may still hide a function
//! we don't know, as `IFERROR(MYMACRO(A1),0)` does.

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::Area;
use sheetwrite_document::{A1Reference, AffectedFormulas, Problem, ProblemCode};
use sheetwrite_engine::{check_formula_syntax, function_names, local_names};

use crate::formula_tokens::{BareName, FirstArgument, FormulaTokens};
use crate::workbook_file::{SheetCell, SheetIndexes, WorkbookFile};

/// The questions to `CELL` and `INFO` that don't ask for a format or for the program.
const ANSWERED_BY_CELL: [&str; 5] = ["address", "col", "contents", "row", "type"];
const ANSWERED_BY_INFO: [&str; 2] = ["numfile", "recalc"];

/// The engine takes a function by its name alone, as in `GROUPBY(A1:A9,B1:B9,SUM)`, only here.
const TAKING_FUNCTION_NAMES: [&str; 2] = ["GROUPBY", "PIVOTBY"];

/// The functions whose result follows the date.
const ASKING_FOR_THE_DATE: [&str; 2] = ["NOW", "TODAY"];

/// Whether a formula asks for the date, or else one problem for each reason not to calculate, at
/// the first formula it concerns.
pub(crate) fn check_formulas(workbook: &WorkbookFile) -> Result<bool, Vec<Problem>> {
    let mut formulas = FormulaReasons::new(workbook);
    for sheet in &workbook.sheets {
        for (at, formula) in sheet.formulas() {
            formulas.check(formula, || {
                A1Reference::new(Some(&sheet.name), Area::new(at, at))
            });
        }
    }

    let mut date_functions = ASKING_FOR_THE_DATE.iter();
    let asks_for_date = date_functions.any(|&name| formulas.called_functions.contains(name));
    let mut problems = unread_content(workbook, &formulas.called_functions);
    problems.extend(formulas.into_problems());
    if problems.is_empty() {
        Ok(asks_for_date)
    } else {
        Err(problems)
    }
}

/// The formulas of the file that edits replaced and that can't be calculated.
///
/// # Errors
///
/// When one of them fills several cells. Only the result of its first cell is known here, so nobody
/// can tell which other results the edits change.
pub(crate) fn replaced_formulas_without_result(
    workbook: &WorkbookFile,
) -> Result<FxHashSet<SheetCell>, Problem> {
    let mut reasons = FormulaReasons::new(workbook);
    let mut found = FxHashSet::default();
    for (index, sheet) in workbook.sheets.iter().enumerate() {
        for (at, formula) in sheet.replaced_formulas() {
            let count_before = reasons.count;
            reasons.check(formula.text(), || sheet.location_of(at));
            if reasons.count == count_before {
                continue;
            }
            if formula.held_spill().is_some() {
                let message = "This program can't calculate the array formula that the edit \
                               replaces, so it can't tell which results change.";
                let problem = Problem::new(ProblemCode::NotCalculated, message);
                let hint = "Clear the array in Excel and save the workbook first.";
                return Err(problem.at(sheet.location_of(at)).with_hint(hint));
            }

            found.insert((index, at));
        }
    }

    Ok(found)
}

/// What the formulas themselves say.
struct FormulaReasons<'a> {
    known_functions: FxHashSet<String>,
    /// Those that the workbook defines. Whether it can be calculated with them is said once for the
    /// workbook, not for each name.
    own_names: &'a FxHashSet<String>,
    sheet_indexes: SheetIndexes,
    /// In capitals.
    called_functions: FxHashSet<String>,
    count: usize,
    found: Vec<FoundReason>,
    /// The place in `found` of each message, so that a reason counts once.
    places: FxHashMap<String, usize>,
}

struct FoundReason {
    problem: Problem,
    count: u32,
}

impl<'a> FormulaReasons<'a> {
    fn new(workbook: &'a WorkbookFile) -> Self {
        Self {
            known_functions: function_names().into_iter().collect(),
            own_names: &workbook.own_names,
            sheet_indexes: workbook.sheet_indexes(),
            called_functions: FxHashSet::default(),
            count: 0,
            found: Vec::new(),
            places: FxHashMap::default(),
        }
    }

    fn check(&mut self, formula: &str, location: impl Fn() -> A1Reference) {
        // The reader leaves it empty when the file gives the text of a shared formula too late.
        if formula.is_empty() {
            let message = "The formula shares its text with another cell that comes later.";
            self.add(ProblemCode::NotCalculated, message.to_owned(), location());
            return;
        }

        if let Some(fault) = check_formula_syntax(formula) {
            let message = format!("{formula} can't be read: {}", fault.message());
            self.add(ProblemCode::FormulaSyntax, message, location());
            return;
        }

        let tokens = FormulaTokens::of(formula);
        self.check_names(&tokens, &local_names(formula), &location);
        self.check_questions(&tokens, &location);
    }

    fn check_names(
        &mut self,
        tokens: &FormulaTokens<'_>,
        local_names: &[String],
        location: impl Fn() -> A1Reference,
    ) {
        let bare_names: Vec<BareName<'_>> = tokens.bare_names(local_names).collect();
        for bare in &bare_names {
            let is_function = self.known_functions.contains(&bare.name.to_uppercase());
            let is_taken = bare.given_to.is_some_and(|function| {
                let mut taking = TAKING_FUNCTION_NAMES.iter();
                taking.any(|known| known.eq_ignore_ascii_case(function))
            });
            if is_function && !is_taken && !self.own_names.contains(&bare.name.to_lowercase()) {
                let message = format!(
                    "This program can't calculate yet with {} given by its name alone.",
                    bare.name
                );
                self.add(ProblemCode::NotCalculated, message, location());
            }
        }

        let bare = bare_names.iter().map(|bare| bare.name);
        let names = tokens.calls(local_names).chain(bare);
        for name in names.chain(tokens.quoted_workbooks()) {
            let function = name.to_uppercase();
            let is_function = self.known_functions.contains(&function);
            self.called_functions.insert(function);

            let own_name = name.to_lowercase();
            if is_function || self.own_names.contains(&own_name) {
                continue;
            }

            let message = format!("This program doesn't know {name}, which a formula uses.");
            self.add(ProblemCode::UnknownName, message, location());
        }

        for name in tokens.sheet_names() {
            if !self.sheet_indexes.has_all_of(name) {
                let message = format!("The workbook has no sheet {name}, which a formula uses.");
                self.add(ProblemCode::SheetNotFound, message, location());
            }
        }
    }

    fn check_questions(&mut self, tokens: &FormulaTokens<'_>, location: impl Fn() -> A1Reference) {
        for (function, answered) in [
            ("CELL", ANSWERED_BY_CELL.as_slice()),
            ("INFO", ANSWERED_BY_INFO.as_slice()),
        ] {
            let is_answered = |question: FirstArgument<'_>| {
                let text = question.text.map(str::to_lowercase);
                let is_known = text.is_some_and(|asked| answered.contains(&asked.as_str()));
                // `CELL` without a cell asks for the one that is selected.
                is_known && (question.has_another || function != "CELL")
            };
            let mut questions = tokens.texts_given_to(function);
            let asks_more = !questions.all(is_answered);
            if asks_more {
                let message = format!(
                    "{function} may ask for a format, for the selected cell or for the program that \
                     runs the workbook, which this program can't answer."
                );
                self.add(ProblemCode::NotCalculated, message, location());
            }
        }
    }

    fn add(&mut self, code: ProblemCode, message: String, location: A1Reference) {
        self.count += 1;
        if let Some(&place) = self.places.get(&message) {
            self.found[place].count = self.found[place].count.saturating_add(1);
            return;
        }

        self.places.insert(message.clone(), self.found.len());
        self.found.push(FoundReason {
            problem: Problem::new(code, message).at(location),
            count: 1,
        });
    }

    fn into_problems(self) -> impl Iterator<Item = Problem> {
        let reasons = self.found.into_iter();
        reasons.map(|reason| reason.problem.in_places(reason.count))
    }
}

/// Content that isn't read and that a formula of the workbook depends on.
struct UnreadContent<'a> {
    message: &'a str,
    count: u32,
    /// Empty for what belongs to the workbook.
    sheet_names: Vec<&'a str>,
}

fn unread_content(workbook: &WorkbookFile, called_functions: &FxHashSet<String>) -> Vec<Problem> {
    let of_workbook = workbook.problems.iter().map(|content| (content, None));
    let of_sheets = workbook.sheets.iter().flat_map(|sheet| {
        let name = Some(sheet.name.as_str());
        sheet.problems.iter().map(move |content| (content, name))
    });

    let mut found: Vec<UnreadContent<'_>> = Vec::new();
    for (content, sheet_name) in of_workbook.chain(of_sheets) {
        if !can_change_a_result(content, called_functions) {
            continue;
        }

        match found
            .iter_mut()
            .find(|known| known.message == content.message)
        {
            Some(known) => {
                known.count = known.count.saturating_add(content.count.unwrap_or(1));
                known.sheet_names.extend(sheet_name);
            }
            None => found.push(UnreadContent {
                message: &content.message,
                count: content.count.unwrap_or(1),
                sheet_names: sheet_name.into_iter().collect(),
            }),
        }
    }

    found.iter().map(UnreadContent::to_problem).collect()
}

fn can_change_a_result(content: &Problem, called_functions: &FxHashSet<String>) -> bool {
    match content.code.affected_formulas() {
        AffectedFormulas::None => false,
        AffectedFormulas::Calling(functions) => functions
            .iter()
            .any(|function| called_functions.contains(*function)),
        AffectedFormulas::Any => true,
    }
}

impl UnreadContent<'_> {
    fn to_problem(&self) -> Problem {
        let place = if self.sheet_names.is_empty() {
            String::new()
        } else {
            format!(" (on {})", self.sheet_names.join(", "))
        };
        let message = format!("{} The results may depend on this{place}.", self.message);

        Problem::new(ProblemCode::NotCalculated, message).in_places(self.count)
    }
}
