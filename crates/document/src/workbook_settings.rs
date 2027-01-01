use crate::record::{decimal_number, record, whole_number};
use crate::record::{Fields, Input, ObjectWriter, Record};

record! {
    /// What a workbook has once, besides its sheets and objects.
    #[derive(Default)]
    WorkbookSettings {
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
