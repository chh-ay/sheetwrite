//! Reads the first bindings of a query: where its rows come from, up to the binding that
//! declares the column types.

use std::collections::BTreeMap;

use super::forms::{conversions, identifier, name_or_names, names, text, TypeMapping};
use super::{column_pairs, refuse, Outcome, COLUMN_COUNT_MAX, NUMBER_TYPE_LOSS};
use crate::m::expr::{Expr, Kind};
use crate::m::{MSourceKind, HOST_SOURCE_MESSAGE, HOST_SOURCE_REASON, UTF8_CODE_PAGE};
use crate::plan::ColumnType;

const DEFAULT_DELIMITER: u8 = b',';

/// A source with its declared columns.
pub(super) struct TypedSource {
    pub kind: MSourceKind,
    pub source_id: String,
    pub locator: Option<String>,
    pub columns: Vec<(String, ColumnType)>,
    /// How many bindings the source takes.
    pub binding_count: usize,
    pub loss: Option<&'static str>,
}

/// The table a source gives so far.
enum Table<'a> {
    Csv(CsvTable<'a>),
    /// A JSON document, or the value at `path` in it.
    Json {
        locator: &'a str,
        path: Vec<&'a str>,
    },
    /// The records at `path` as a table of the named columns.
    Records {
        locator: &'a str,
        path: Vec<&'a str>,
        names: Vec<&'a str>,
    },
    /// Rows the host supplies; the M does not say which columns they have.
    Host {
        source_id: &'a str,
    },
}

struct CsvTable<'a> {
    locator: &'a str,
    delimiter: u8,
    /// The `Columns` option: how many columns the document has.
    width: Option<usize>,
    header: Header<'a>,
    /// The columns whose empty texts become null.
    blanks: Option<Vec<&'a str>>,
}

/// How the columns of a CSV table got their names. The names decide which field a column reads,
/// so a function applies only in the states where the plan can say what it does.
enum Header<'a> {
    /// `Column1`, `Column2` and so on, as `Csv.Document` returns them.
    Numbered,
    /// Names given by position.
    Named(Vec<String>),
    /// The fields of the first record, which the M does not list.
    Promoted,
    /// Some of the promoted columns.
    Selected(Vec<&'a str>),
}

/// The bindings up to the one that declares the column types.
pub(super) fn typed_source(bindings: &[(String, Expr)]) -> Outcome<TypedSource> {
    let Some(((first_name, first), following)) = bindings.split_first() else {
        return refuse("source", "let");
    };
    let mut table = first_table(first)?;
    let mut previous = first_name.as_str();

    for (index, (name, expression)) in following.iter().enumerate() {
        if expression.function_name() == "Table.TransformColumnTypes" {
            let declared = input_and_rest(expression, previous)?;
            // The source and this binding come before `index` counted from the second one.
            return table.typed(conversions(declared)?, index + 2);
        }

        table = table.apply(expression, previous)?;
        previous = name;
    }

    refuse("schema", "Table.TransformColumnTypes")
}

/// The arguments after the table, which must be the previous binding.
fn input_and_rest<'a>(expression: &'a Expr, previous: &str) -> Outcome<&'a [Expr]> {
    let function = expression.function_name();
    let Some((input, rest)) = expression
        .call()
        .and_then(|(_, arguments)| arguments.split_first())
    else {
        return refuse("schema", function);
    };
    if identifier(input) != Some(previous) {
        return refuse("schema", function);
    }

    Ok(rest)
}

fn first_table(expression: &Expr) -> Outcome<Table<'_>> {
    if let Some(arguments) = expression.call_of("Csv.Document") {
        return csv_document(arguments).map(Table::Csv);
    }

    if let Some(arguments) = expression.call_of("Json.Document") {
        let [contents, ..] = arguments else {
            return refuse("source", "Json.Document");
        };
        return Ok(Table::Json {
            locator: web_locator(contents)?,
            path: Vec::new(),
        });
    }

    let host = match expression.read() {
        Kind::Field(Some(row), field) if field == "Content" => workbook_table(row),
        Kind::Error(record) => host_source_marker(record),
        Kind::Null
        | Kind::Logical(_)
        | Kind::Number(_)
        | Kind::Text(_)
        | Kind::Identifier(_)
        | Kind::List(_)
        | Kind::Record(_)
        | Kind::Field(..)
        | Kind::Item(..)
        | Kind::Call(..)
        | Kind::Each(_)
        | Kind::Let(..)
        | Kind::Not(_)
        | Kind::Negate(_)
        | Kind::Compare(..)
        | Kind::Junction(..)
        | Kind::Arithmetic(..)
        | Kind::Type(_) => None,
    };
    host.map_or_else(
        || refuse("source", expression.function_name()),
        |source_id| Ok(Table::Host { source_id }),
    )
}

/// `Web.Contents(url)`; its options, such as headers, are for the host to supply.
fn web_locator(expression: &Expr) -> Outcome<&str> {
    let Some([url, ..]) = expression.call_of("Web.Contents") else {
        return refuse("source", expression.function_name());
    };

    text(url)
        .filter(|locator| !locator.is_empty())
        .map_or_else(|| refuse("source", "Web.Contents"), Ok)
}

/// The one field of a record, which must be `name`.
fn only_field<'a>(record: &'a Expr, name: &str) -> Option<&'a Expr> {
    let Kind::Record(fields) = record.read() else {
        return None;
    };
    let [(field, value)] = fields.as_slice() else {
        return None;
    };

    (field == name).then_some(value)
}

/// `Excel.CurrentWorkbook(){[Name = "Table"]}`, the row whose `Content` is a workbook table that
/// the host supplies.
fn workbook_table(row: &Expr) -> Option<&str> {
    let Kind::Item(workbook, selector) = row.read() else {
        return None;
    };
    // An argument here would be left unread, and so refuse the query.
    workbook.call_of("Excel.CurrentWorkbook")?;

    only_field(selector, "Name").and_then(text)
}

/// The error that export writes for a source the host supplies; its record names the source.
fn host_source_marker(record: &Expr) -> Option<&str> {
    let [reason, message, detail] = record.call_of("Error.Record")? else {
        return None;
    };
    if text(reason) != Some(HOST_SOURCE_REASON) || text(message) != Some(HOST_SOURCE_MESSAGE) {
        return None;
    }

    only_field(detail, "SourceId").and_then(text)
}

/// `Csv.Document(Web.Contents(url), [options])`.
fn csv_document(arguments: &[Expr]) -> Outcome<CsvTable<'_>> {
    let [contents, options @ ..] = arguments else {
        return refuse("source", "Csv.Document");
    };
    let mut table = CsvTable {
        locator: web_locator(contents)?,
        delimiter: DEFAULT_DELIMITER,
        width: None,
        header: Header::Numbered,
        blanks: None,
    };

    let Some(record) = options.first() else {
        return Ok(table);
    };
    let Kind::Record(fields) = record.read() else {
        return refuse("source", "Csv.Document");
    };
    for (name, value) in fields {
        if !table.set_option(name, value) {
            return refuse("source", format!("Csv.Document {name}"));
        }
    }

    Ok(table)
}

impl<'a> CsvTable<'a> {
    /// Whether the engine reads the document as this option says.
    fn set_option(&mut self, name: &str, value: &Expr) -> bool {
        match name {
            "Delimiter" => {
                let Some([delimiter]) = text(value).map(str::as_bytes) else {
                    return false;
                };
                self.delimiter = *delimiter;
                crate::csv::is_delimiter(*delimiter)
            }
            "Columns" => {
                self.width = if let Kind::Number(count) = value.read() {
                    (1..=COLUMN_COUNT_MAX).find(|width| *count == f64::from(*width))
                } else {
                    None
                }
                .and_then(|width| usize::try_from(width).ok());
                self.width.is_some()
            }
            "Encoding" => {
                matches!(value.read(), Kind::Number(page) if *page == f64::from(UTF8_CODE_PAGE))
            }
            "QuoteStyle" => identifier(value) == Some("QuoteStyle.Csv"),
            "CsvStyle" => identifier(value) == Some("CsvStyle.QuoteAfterDelimiter"),
            _ => false,
        }
    }

    fn apply(mut self, function: &'a str, arguments: &'a [Expr]) -> Outcome<Self> {
        let is_unchanged = self.blanks.is_none();
        self.header = match (self.header, function, arguments) {
            (Header::Numbered, "Table.PromoteHeaders", options) if is_unchanged => {
                if let Some(record) = options.first() {
                    check_promotion(record)?;
                }
                Header::Promoted
            }
            (Header::Numbered, "Table.RenameColumns", [renames, ..]) if is_unchanged => {
                Header::Named(numbered_names(self.width, renames)?)
            }
            (header @ (Header::Promoted | Header::Selected(_)), "Table.SelectColumns", list) => {
                let Some(selected) = list.first().and_then(name_or_names) else {
                    return refuse("schema", function);
                };
                if let Header::Selected(known) = header {
                    check_known(&selected, &known)?;
                }
                Header::Selected(selected)
            }
            (header, "Table.ReplaceValue", [old, new, replacer, list, ..]) if is_unchanged => {
                let is_blank_to_null = text(old) == Some("")
                    && matches!(new.read(), Kind::Null)
                    && identifier(replacer) == Some("Replacer.ReplaceValue");
                let Some(blanks) = names(list).filter(|_| is_blank_to_null) else {
                    return refuse("schema", function);
                };
                if let Header::Selected(known) = &header {
                    check_known(&blanks, known)?;
                }
                self.blanks = Some(blanks);
                header
            }
            _ => return refuse("schema", function),
        };

        Ok(self)
    }

    /// The columns of the document in the order the plan reads them, given the `listed` ones.
    fn column_names(&self, listed: &[&str]) -> Outcome<Vec<String>> {
        let width = self.width.unwrap_or(listed.len());
        let (columns, is_whole_document) = match &self.header {
            Header::Numbered => ((1..=width).map(numbered).collect(), true),
            Header::Named(columns) => (columns.clone(), true),
            Header::Promoted => (owned(listed), true),
            Header::Selected(columns) => (owned(columns), false),
        };

        // `Columns` says how many columns there are, so a different number of names leaves some
        // out that the result would lack without a message.
        let fits = if is_whole_document {
            columns.len() == width
        } else {
            self.width.is_none_or(|count| columns.len() <= count)
        };
        if fits {
            Ok(columns)
        } else {
            refuse("source", "Csv.Document Columns")
        }
    }

    /// The plan turns the empty texts of every column to null or of none, so the replacement
    /// must name them all.
    fn empty_is_null(&self, columns: &[String]) -> Outcome<bool> {
        let Some(blanks) = &self.blanks else {
            return Ok(false);
        };

        let mut replaced = blanks.clone();
        replaced.sort_unstable();
        if columns
            .iter()
            .all(|column| replaced.binary_search(&column.as_str()).is_ok())
        {
            Ok(true)
        } else {
            refuse("argument", "Table.ReplaceValue")
        }
    }
}

fn numbered(position: usize) -> String {
    format!("Column{position}")
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn check_known(used: &[&str], known: &[&str]) -> Outcome<()> {
    let mut sorted = known.to_vec();
    sorted.sort_unstable();
    used.iter()
        .find(|name| sorted.binary_search(name).is_err())
        .map_or(Ok(()), |name| refuse("column", *name))
}

/// Every field of a CSV document is text, which `PromoteAllScalars` promotes either way.
fn check_promotion(record: &Expr) -> Outcome<()> {
    let is_all_scalars = only_field(record, "PromoteAllScalars")
        .is_some_and(|value| matches!(value.read(), Kind::Logical(_)));
    if is_all_scalars {
        Ok(())
    } else {
        refuse("argument", "Table.PromoteHeaders")
    }
}

/// The names of a document's columns after some of `Column1`, `Column2` and so on are renamed.
/// Without a known width, the renamed columns must be all of them, from the first.
fn numbered_names(width: Option<usize>, renames: &Expr) -> Outcome<Vec<String>> {
    const FUNCTION: &str = "Table.RenameColumns";

    let Some(renamed) = column_pairs(renames) else {
        return refuse("schema", FUNCTION);
    };
    let mut names: Vec<Option<&str>> = vec![None; width.unwrap_or(renamed.len())];
    for (old, new) in renamed {
        let slot = old
            .strip_prefix("Column")
            .and_then(|digits| digits.parse::<usize>().ok())
            .filter(|position| numbered(*position) == old)
            .and_then(|position| names.get_mut(position.checked_sub(1)?));
        let (Some(name @ None), Some(new_name)) = (slot, text(new)) else {
            return refuse("schema", FUNCTION);
        };
        *name = Some(new_name);
    }

    Ok(names
        .iter()
        .enumerate()
        .map(|(index, name)| name.map_or_else(|| numbered(index + 1), str::to_owned))
        .collect())
}

/// The field names of a chain of accesses such as `Source[data][items]`, and what it starts from.
fn field_path(expression: &Expr) -> (Vec<&str>, &Expr) {
    let mut fields = Vec::new();
    let mut current = expression;
    while let Kind::Field(Some(target), field) = current.read() {
        fields.push(field.as_str());
        current = target;
    }

    fields.reverse();
    (fields, current)
}

impl<'a> Table<'a> {
    /// The table after one more binding.
    fn apply(self, expression: &'a Expr, previous: &str) -> Outcome<Self> {
        let function = expression.function_name();
        match self {
            Table::Csv(table) => table
                .apply(function, input_and_rest(expression, previous)?)
                .map(Table::Csv),
            Table::Json { locator, mut path } => {
                if let Some(arguments) = expression.call_of("Table.FromRecords") {
                    return records(locator, path, arguments, previous);
                }

                let (fields, root) = field_path(expression);
                if fields.is_empty() || identifier(root) != Some(previous) {
                    return refuse("schema", function);
                }
                path.extend(fields);
                Ok(Table::Json { locator, path })
            }
            Table::Records { .. } | Table::Host { .. } => refuse("schema", function),
        }
    }

    /// The typed columns: each listed type applies to its column, and other known columns stay
    /// mixed. A source that does not say its columns has the listed ones.
    fn typed(
        self,
        conversions: Vec<(&str, TypeMapping)>,
        binding_count: usize,
    ) -> Outcome<TypedSource> {
        let listed: Vec<&str> = conversions.iter().map(|entry| entry.0).collect();
        let loss = conversions
            .iter()
            .any(|entry| !entry.1.is_exact)
            .then_some(NUMBER_TYPE_LOSS);
        let (names, kind, source_id, locator) = match self {
            Table::Csv(table) => {
                let names = table.column_names(&listed)?;
                let kind = MSourceKind::Csv {
                    delimiter: table.delimiter,
                    headers: matches!(table.header, Header::Promoted | Header::Selected(_)),
                    empty_is_null: table.empty_is_null(&names)?,
                };
                (names, kind, table.locator, Some(table.locator))
            }
            Table::Records {
                locator,
                path,
                names,
            } => {
                let kind = MSourceKind::Json { path: owned(&path) };
                (owned(&names), kind, locator, Some(locator))
            }
            Table::Host { source_id } => (owned(&listed), MSourceKind::Host, source_id, None),
            Table::Json { .. } => return refuse("schema", "Table.TransformColumnTypes"),
        };
        Ok(TypedSource {
            kind,
            source_id: source_id.to_owned(),
            locator: locator.map(str::to_owned),
            columns: typed_columns(names, conversions)?,
            binding_count,
            loss,
        })
    }
}

/// `Table.FromRecords(records, names, MissingField.UseNull)`: the engine also gives null for a
/// missing field. The records may be navigated inline, as in `Source[data][items]`.
fn records<'a>(
    locator: &'a str,
    mut path: Vec<&'a str>,
    arguments: &'a [Expr],
    previous: &str,
) -> Outcome<Table<'a>> {
    const FUNCTION: &str = "Table.FromRecords";

    let [input, list, missing, ..] = arguments else {
        return refuse("schema", FUNCTION);
    };
    let (fields, root) = field_path(input);
    if identifier(root) != Some(previous) || identifier(missing) != Some("MissingField.UseNull") {
        return refuse("schema", FUNCTION);
    }
    let Some(columns) = names(list) else {
        return refuse("schema", FUNCTION);
    };

    path.extend(fields);
    Ok(Table::Records {
        locator,
        path,
        names: columns,
    })
}

fn typed_columns(
    names: Vec<String>,
    conversions: Vec<(&str, TypeMapping)>,
) -> Outcome<Vec<(String, ColumnType)>> {
    let mut types: BTreeMap<&str, ColumnType> = BTreeMap::new();
    for (name, mapping) in conversions {
        if types.insert(name, mapping.column_type).is_some() {
            return refuse("argument", "Table.TransformColumnTypes");
        }
    }

    let columns = names
        .into_iter()
        .map(|name| {
            let column_type = types.remove(name.as_str()).unwrap_or(ColumnType::Mixed);
            (name, column_type)
        })
        .collect();
    // A type that is left names a column the table does not have.
    types
        .into_keys()
        .next()
        .map_or(Ok(columns), |name| refuse("column", name))
}
