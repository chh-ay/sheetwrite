use sheetwrite_document::query::QuerySource;

use crate::column::Batch;
use crate::limits::{Diagnostic, Limits};

const UTF8_BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Reads the bytes of a source, in UTF-8. It never fetches a locator or guesses a type. A
/// source whose rows the app supplies has no bytes, so it is a `format` failure.
pub fn parse_source(
    bytes: &[u8],
    source: &QuerySource,
    limits: &Limits,
) -> Result<Batch, Diagnostic> {
    if bytes.len() > limits.max_source_bytes {
        return Err(Diagnostic::limit());
    }

    let document = bytes.strip_prefix(UTF8_BYTE_ORDER_MARK).unwrap_or(bytes);
    match source {
        QuerySource::Json(json) => crate::source_json::parse(document, json, limits),
        QuerySource::Csv(csv) => {
            let Ok(text) = std::str::from_utf8(document) else {
                return Err(Diagnostic::new("csv"));
            };
            crate::csv::parse(text, csv, limits)
        }
        QuerySource::Host(_) => Err(Diagnostic::new("format")),
    }
}
