use crate::types::Value;

pub(crate) trait PivotSource {
    fn rows(&self) -> usize;
    /// The rows from here on have no values yet, and [`Self::value`] is blank for them.
    fn rows_with_values(&self) -> usize {
        self.rows()
    }
    fn width(&self) -> usize;
    fn header(&self, field: usize) -> Value;
    fn value(&self, row: usize, field: usize) -> Value;
}
