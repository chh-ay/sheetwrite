use crate::record::{decimal_number, record, whole_number};
use crate::record::{Fields, Input, ObjectWriter, Record};
use crate::sheet_protection::WorkbookProtection;

record! {
    /// What a workbook has once, besides its sheets and objects.
    #[derive(Default)]
    WorkbookSettings {
        protection: Option<WorkbookProtection> = "protection",
        calculation: CalculationSettings = "calculation",
    }
}

/// How formulas are calculated that depend on their own result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalculationSettings {
    /// Else they show 0.
    pub iterates: bool,
    pub iterations_max: IterationCount,
    /// It ends once no result changes by more than this.
    pub change_max: LargestChange,
}

whole_number! {
    /// As many as Excel takes.
    IterationCount(u32), 1..=32_767
}

decimal_number! {
    LargestChange, 0.0..=f64::MAX
}

/// Those of a new workbook in Excel.
impl Default for CalculationSettings {
    fn default() -> Self {
        Self {
            iterates: false,
            iterations_max: IterationCount(100),
            change_max: LargestChange(0.001),
        }
    }
}

impl Record for CalculationSettings {
    const CAN_BE_LEFT_OUT: bool = true;

    fn read(input: &mut Input<'_, '_>) -> Self {
        if input.is_null() {
            return Self::default();
        }

        let fields = Fields::open(input, &["iterates", "maxIterations", "maxChange"]);
        Self {
            iterates: fields.field("iterates"),
            iterations_max: fields.field("maxIterations"),
            change_max: fields.field("maxChange"),
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        object.field("iterates", &self.iterates);
        object.field("maxIterations", &self.iterations_max);
        object.field("maxChange", &self.change_max);
        object.close();
    }

    fn is_left_out(&self) -> bool {
        *self == Self::default()
    }
}

/// One setting is one change, so that two people can change different ones at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkbookChange {
    Protection(Option<Box<WorkbookProtection>>),
    /// Its three values belong together: a limit says nothing without the others.
    Calculation(CalculationSettings),
}

impl WorkbookSettings {
    /// Returns the change that undoes this one; `None` when nothing is different.
    pub(crate) fn change(&mut self, change: WorkbookChange) -> Option<WorkbookChange> {
        match change {
            WorkbookChange::Protection(protection) => {
                let new = protection.map(|own| *own);
                (self.protection != new).then(|| {
                    let before = std::mem::replace(&mut self.protection, new);
                    WorkbookChange::Protection(before.map(Box::new))
                })
            }
            WorkbookChange::Calculation(new) => (self.calculation != new).then(|| {
                let before = std::mem::replace(&mut self.calculation, new);
                WorkbookChange::Calculation(before)
            }),
        }
    }
}

const PROTECTION: &str = "protection";
const CALCULATION: &str = "calculation";

/// An object with the one setting that changes. `null` takes a protection away.
impl Record for WorkbookChange {
    fn read(input: &mut Input<'_, '_>) -> Self {
        let fields = Fields::open(input, &[PROTECTION, CALCULATION]);
        let calculates = fields.has(CALCULATION);
        if fields.has(PROTECTION) == calculates {
            input.refuse();
        }

        if calculates {
            Self::Calculation(fields.field(CALCULATION))
        } else {
            Self::Protection(fields.field(PROTECTION))
        }
    }

    fn write(&self, out: &mut String) {
        let mut object = ObjectWriter::open(out);
        match self {
            Self::Protection(protection) => object.field_always(PROTECTION, protection),
            Self::Calculation(calculation) => object.field_always(CALCULATION, calculation),
        }
        object.close();
    }
}

#[cfg(test)]
mod tests;
