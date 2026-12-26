use sheetwrite_base::number::number_conversion::usize_from_u32;
use sheetwrite_document::query::CsvSource;
use sheetwrite_document::query::Delimiter;
use sheetwrite_document::query::HostSource;
use sheetwrite_document::query::JsonSource;
use sheetwrite_document::query::PublicLocator;
use sheetwrite_document::query::QueryColumnType;
use sheetwrite_document::query::QueryColumns;
use sheetwrite_document::query::QuerySource;
use sheetwrite_document::query::RecordPath;
use sheetwrite_document::query::SourceId;

use super::arguments::{conversions, identifier, name_or_names, names, text, Conversion};
use super::{column_pairs, refuse, Outcome, COLUMN_COUNT_MAX};
use crate::name_index::NameIndex;
use crate::power_query::syntax::{Expr, Kind};
use crate::power_query::{HOST_SOURCE_MESSAGE, HOST_SOURCE_REASON, UTF8_CODE_PAGE};

pub(super) type DeclaredColumn = (String, QueryColumnType);

pub(super) struct TypedSource<'a> {
    pub origin: Origin<'a>,
    pub columns: Vec<DeclaredColumn>,
    pub binding_count: usize,
    pub loss: Option<&'static str>,
}

/// A source without its columns, which have no ids yet.
pub(super) enum Origin<'a> {
    Csv {
        locator: &'a str,
        delimiter: Delimiter,
        has_no_header_row: bool,
        keeps_empty_text: bool,
    },
    Json {
        locator: &'a str,
        path: Vec<&'a str>,
    },
    Host {
        source_id: &'a str,
    },
}

impl Origin<'_> {
    /// A file is called by its address, as the M names it in no other way.
    pub(super) fn with_columns(self, columns: QueryColumns) -> Outcome<QuerySource> {
        const FUNCTION: &str = "Web.Contents";

        let web = |address: &str| {
            SourceId::new(address)
                .zip(PublicLocator::new(address))
                .map_or_else(|| refuse("source", FUNCTION), Ok)
        };

        Ok(match self {
            Self::Csv {
                locator,
                delimiter,
                has_no_header_row,
                keeps_empty_text,
            } => {
                let (source_id, address) = web(locator)?;
                QuerySource::Csv(CsvSource {
                    source_id,
                    locator: Some(address),
                    columns,
                    delimiter,
                    has_no_header_row,
                    keeps_empty_text,
                })
            }
            Self::Json { locator, path } => {
                let (source_id, address) = web(locator)?;
                let Some(members) = RecordPath::new(owned(&path)) else {
                    return refuse("limit", "Json.Document");
                };
                QuerySource::Json(JsonSource {
                    source_id,
                    locator: Some(address),
                    columns,
                    path: members,
                })
            }
            Self::Host { source_id } => {
                let Some(id) = SourceId::new(source_id) else {
                    return refuse("source", source_id);
                };
                QuerySource::Host(HostSource {
                    source_id: id,
                    columns,
                })
            }
        })
    }
}

enum Table<'a> {
    Csv(CsvTable<'a>),
    Json {
        locator: &'a str,
        path: Vec<&'a str>,
    },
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
    delimiter: Delimiter,
    width: Option<usize>,
    header: Header<'a>,
    blanks: Option<Vec<&'a str>>,
}

/// How the columns of a CSV table got their names. The names decide which field a column reads,
/// so a function applies only in the states where the plan can say what it does.
enum Header<'a> {
    Numbered,
    Named(Vec<String>),
    /// The fields of the first record, which the M does not list.
    Promoted,
    Selected(Vec<&'a str>),
}

pub(super) fn typed_source(bindings: &[(String, Expr)]) -> Outcome<TypedSource<'_>> {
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

fn only_field<'a>(record: &'a Expr, name: &str) -> Option<&'a Expr> {
    let Kind::Record(fields) = record.read() else {
        return None;
    };
    let [(field, value)] = fields.as_slice() else {
        return None;
    };

    (field == name).then_some(value)
}

fn workbook_table(row: &Expr) -> Option<&str> {
    let Kind::Item(workbook, selector) = row.read() else {
        return None;
    };
    // An argument here would be left unread, and so refuse the query.
    workbook.call_of("Excel.CurrentWorkbook")?;

    only_field(selector, "Name").and_then(text)
}

fn host_source_marker(record: &Expr) -> Option<&str> {
    let [reason, message, detail] = record.call_of("Error.Record")? else {
        return None;
    };
    if text(reason) != Some(HOST_SOURCE_REASON) || text(message) != Some(HOST_SOURCE_MESSAGE) {
        return None;
    }

    only_field(detail, "SourceId").and_then(text)
}

fn csv_document(arguments: &[Expr]) -> Outcome<CsvTable<'_>> {
    let [contents, options @ ..] = arguments else {
        return refuse("source", "Csv.Document");
    };
    let mut table = CsvTable {
        locator: web_locator(contents)?,
        delimiter: Delimiter::COMMA,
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
            return refuse("source", &format!("Csv.Document {name}"));
        }
    }

    Ok(table)
}

impl<'a> CsvTable<'a> {
    fn set_option(&mut self, name: &str, value: &Expr) -> bool {
        match name {
            "Delimiter" => {
                let Some([character]) = text(value).map(str::as_bytes) else {
                    return false;
                };
                let Some(delimiter) = Delimiter::new(*character) else {
                    return false;
                };
                self.delimiter = delimiter;
                true
            }
            "Columns" => {
                self.width = if let Kind::Number(count) = value.read() {
                    (1..=COLUMN_COUNT_MAX).find(|width| *count == f64::from(*width))
                } else {
                    None
                }
                .map(usize_from_u32);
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

    /// A source keeps the empty texts of every column or of none, so a replacement must name
    /// them all.
    fn keeps_empty_text(&self, columns: &[String]) -> Outcome<bool> {
        let Some(blanks) = &self.blanks else {
            return Ok(true);
        };

        let replaced = NameIndex::new(blanks);
        if columns.iter().all(|column| replaced.contains(column)) {
            Ok(false)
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
    let index = NameIndex::new(known);
    used.iter()
        .find(|name| !index.contains(name))
        .map_or(Ok(()), |name| refuse("column", name))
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

    /// A source that does not say its columns has the listed ones.
    fn typed(
        self,
        conversions: Vec<Conversion<'_>>,
        binding_count: usize,
    ) -> Outcome<TypedSource<'a>> {
        let listed: Vec<&str> = conversions.iter().map(|entry| entry.0).collect();
        let loss = conversions.iter().find_map(|entry| entry.1.loss);
        let (names, origin) = match self {
            Table::Csv(table) => {
                let names = table.column_names(&listed)?;
                let origin = Origin::Csv {
                    locator: table.locator,
                    delimiter: table.delimiter,
                    has_no_header_row: matches!(table.header, Header::Numbered | Header::Named(_)),
                    keeps_empty_text: table.keeps_empty_text(&names)?,
                };
                (names, origin)
            }
            Table::Records {
                locator,
                path,
                names,
            } => (owned(&names), Origin::Json { locator, path }),
            Table::Host { source_id } => (owned(&listed), Origin::Host { source_id }),
            Table::Json { .. } => return refuse("schema", "Table.TransformColumnTypes"),
        };
        Ok(TypedSource {
            origin,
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
    conversions: Vec<Conversion<'_>>,
) -> Outcome<Vec<DeclaredColumn>> {
    let mut types = vec![QueryColumnType::Mixed; names.len()];
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    let index = NameIndex::new(&known);
    for (name, mapping) in conversions {
        let Some(slot) = index
            .position(name)
            .and_then(|column| types.get_mut(column))
        else {
            return refuse("column", name);
        };
        *slot = mapping.column_type;
    }

    Ok(names.into_iter().zip(types).collect())
}
