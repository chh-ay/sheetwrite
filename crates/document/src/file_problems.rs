use sheetwrite_base::{Area, CellPos};

use crate::address::A1Reference;
use crate::problem::{Problem, ProblemCode};

/// Problems of one code with a text or a place of their own, such as formulas that can't be read. A
/// file could bring any number of them.
const OWN_TEXTS_MAX: usize = 100;

/// A code and the text that goes with it.
pub type Loss<'a> = (ProblemCode, &'a str);

/// Collects what a file loses on its way into a workbook or out of one.
/// [`Problems`](crate::Problems) is the finished list for an answer.
#[derive(Debug, Clone, Default)]
pub struct FileProblems {
    sheet_name: Option<String>,
    found: Vec<Problem>,
    /// The places in `found` that count the rest of a code.
    rests: Vec<(ProblemCode, usize)>,
}

impl FileProblems {
    #[must_use]
    pub fn on_sheet(name: &str) -> Self {
        Self {
            sheet_name: Some(name.to_owned()),
            ..Self::default()
        }
    }

    /// Counts equal problems as one, with the first place.
    #[cold]
    pub fn report(&mut self, loss: Loss<'_>, cell: Option<CellPos>) {
        let is_equal = |problem: &Problem| (problem.code, problem.message.as_str()) == loss;
        match self.found.iter().position(is_equal) {
            Some(index) => self.count_again(index),
            None => self.add(loss, self.location_of(cell)),
        }
    }

    /// Counts only those of the same place as one. After the first ones, the others count as one,
    /// with the text that `the_rest` gives for their number.
    #[cold]
    pub fn report_own(
        &mut self,
        loss: Loss<'_>,
        the_rest: fn(u32) -> String,
        cell: Option<CellPos>,
    ) {
        let location = self.location_of(cell);
        let is_equal = |problem: &Problem| {
            (problem.code, problem.message.as_str()) == loss && problem.location == location
        };
        if let Some(index) = self.found.iter().position(is_equal) {
            self.count_again(index);
            return;
        }

        let of_code = self.found.iter().filter(|problem| problem.code == loss.0);
        if of_code.count() < OWN_TEXTS_MAX {
            self.add(loss, location);
            return;
        }

        let mut rests = self.rests.iter();
        if let Some(&(_, index)) = rests.find(|(code, _)| *code == loss.0) {
            self.count_again(index);
            let problem = &mut self.found[index];
            problem.message = the_rest(problem.count.unwrap_or(1));
        } else {
            self.rests.push((loss.0, self.found.len()));
            self.add((loss.0, &the_rest(1)), location);
        }
    }

    /// For one that is complete, with its place.
    pub fn add_complete(&mut self, problem: Problem) {
        self.found.push(problem);
    }

    #[must_use]
    pub fn as_slice(&self) -> &[Problem] {
        &self.found
    }

    fn location_of(&self, cell: Option<CellPos>) -> Option<A1Reference> {
        cell.map(|at| A1Reference::new(self.sheet_name.as_deref(), Area::new(at, at)))
    }

    fn count_again(&mut self, index: usize) {
        let count = &mut self.found[index].count;
        *count = Some(count.unwrap_or(1).saturating_add(1));
    }

    fn add(&mut self, (code, message): Loss<'_>, location: Option<A1Reference>) {
        let mut problem = Problem::new(code, message);
        problem.location = location;
        self.found.push(problem);
    }
}
