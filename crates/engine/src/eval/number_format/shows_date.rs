use sheetwrite_document::NumberFormat;

use super::NumberForm;

pub(crate) fn shows_date(format: &NumberFormat) -> bool {
    match format {
        // 14 to 17 and 22 are dates everywhere, the others in East Asian versions of Excel. The
        // numbers between them are times.
        NumberFormat::BuiltIn(number) => {
            matches!(number.get(), 14..=17 | 22 | 27..=31 | 36 | 50..=54 | 57 | 58)
        }
        NumberFormat::Code(code) => NumberForm::of_code(code.as_str()) == NumberForm::Date,
    }
}
