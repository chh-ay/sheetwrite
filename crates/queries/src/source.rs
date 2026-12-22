//! Sources are parsed in Rust directly into the declared typed columns.

use crate::column::Batch;
use crate::csv::CsvOptions;
use crate::plan::{Diagnostic, Limits, SourceSpec};

const UTF8_BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";

/// Parses bytes that the host supplies, in UTF-8, or for CSV in the encoding that
/// their byte order mark names. It never fetches a locator or infers column types.
pub fn parse_source(bytes: &[u8], spec: &SourceSpec, limits: &Limits) -> Result<Batch, Diagnostic> {
    if bytes.len() > limits.max_source_bytes {
        return Err(Diagnostic::limit());
    }

    match spec {
        SourceSpec::Json { columns, path } => {
            let document = bytes.strip_prefix(UTF8_BYTE_ORDER_MARK).unwrap_or(bytes);
            crate::source_json::parse(document, columns, path, limits)
        }
        SourceSpec::Csv {
            columns,
            delimiter,
            headers,
            empty_is_null,
        } => {
            let options = CsvOptions {
                delimiter: *delimiter,
                headers: *headers,
                empty_is_null: *empty_is_null,
            };
            crate::csv::parse(bytes, columns, options, limits)
        }
    }
}
