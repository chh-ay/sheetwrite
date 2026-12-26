use sheetwrite_document::query::QueryColumnType;

use super::{refuse, Outcome};
use crate::name_index::NameIndex;
use crate::power_query::syntax::{Expr, Kind};
use crate::power_query::CULTURE;

type ExprPair<'a> = (&'a Expr, &'a Expr);
type ColumnPair<'a> = (&'a str, &'a Expr);
pub(super) type Conversion<'a> = (&'a str, TypeMapping);

pub(super) fn text(expression: &Expr) -> Option<&str> {
    if let Kind::Text(value) = expression.read() {
        Some(value)
    } else {
        None
    }
}

pub(super) fn identifier(expression: &Expr) -> Option<&str> {
    if let Kind::Identifier(name) = expression.read() {
        Some(name)
    } else {
        None
    }
}

pub(super) fn is_number(expression: &Expr, expected: f64) -> bool {
    matches!(expression.read(), Kind::Number(value) if *value == expected)
}

pub(super) fn names(expression: &Expr) -> Option<Vec<&str>> {
    let Kind::List(items) = expression.read() else {
        return None;
    };

    items.iter().map(text).collect()
}

/// A list of texts, or one text where M types the parameter `any` and takes a single name too.
pub(super) fn name_or_names(expression: &Expr) -> Option<Vec<&str>> {
    text(expression).map_or_else(|| names(expression), |name| Some(vec![name]))
}

pub(super) fn pairs(expression: &Expr) -> Option<Vec<ExprPair<'_>>> {
    let Kind::List(items) = expression.read() else {
        return None;
    };

    items.iter().map(pair).collect()
}

fn pair(expression: &Expr) -> Option<ExprPair<'_>> {
    let Kind::List(items) = expression.read() else {
        return None;
    };
    let [left, right] = items.as_slice() else {
        return None;
    };

    Some((left, right))
}

/// A list of `{column name, value}` pairs, or one such pair, which M takes without the outer
/// list.
pub(super) fn column_pairs(expression: &Expr) -> Option<Vec<ColumnPair<'_>>> {
    if let Some((left, right)) = pair(expression) {
        if let Some(name) = text(left) {
            return Some(vec![(name, right)]);
        }
    }

    pairs(expression)?
        .into_iter()
        .map(|(left, right)| Some((text(left)?, right)))
        .collect()
}

pub(super) struct TypeMapping {
    pub column_type: QueryColumnType,
    /// Whether M converts to this type as the engine does. Whole-number and currency types also
    /// round, and a percentage reads `50%` as 0.5, which no plan type says.
    pub is_exact: bool,
}

pub(super) fn type_mapping(expression: &Expr) -> Outcome<TypeMapping> {
    let (column_type, is_exact) = match expression.read() {
        Kind::Type(name) => match name.as_str() {
            "number" => (QueryColumnType::Number, true),
            "text" => (QueryColumnType::Text, true),
            "logical" => (QueryColumnType::Logical, true),
            "date" => (QueryColumnType::Date, true),
            "datetime" => (QueryColumnType::DateTime, true),
            "any" => (QueryColumnType::Mixed, true),
            _ => return refuse("type", name),
        },
        Kind::Identifier(name) => match name.as_str() {
            "Number.Type" | "Double.Type" | "Decimal.Type" => (QueryColumnType::Number, true),
            "Int64.Type" | "Int32.Type" | "Int16.Type" | "Int8.Type" | "Currency.Type"
            | "Percentage.Type" | "Single.Type" => (QueryColumnType::Number, false),
            "Text.Type" => (QueryColumnType::Text, true),
            "Logical.Type" => (QueryColumnType::Logical, true),
            "Date.Type" => (QueryColumnType::Date, true),
            "DateTime.Type" => (QueryColumnType::DateTime, true),
            "Any.Type" => (QueryColumnType::Mixed, true),
            _ => return refuse("type", name),
        },
        Kind::Null
        | Kind::Logical(_)
        | Kind::Number(_)
        | Kind::Text(_)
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
        | Kind::Error(_) => return refuse("type", expression.function_name()),
    };

    Ok(TypeMapping {
        column_type,
        is_exact,
    })
}

pub(super) fn conversions(arguments: &[Expr]) -> Outcome<Vec<Conversion<'_>>> {
    const FUNCTION: &str = "Table.TransformColumnTypes";

    let Some((list, options)) = arguments.split_first() else {
        return refuse("step", FUNCTION);
    };
    if let Some(culture) = options.first() {
        check_culture(culture)?;
    }

    let Some(items) = column_pairs(list) else {
        return refuse("step", FUNCTION);
    };
    let converted: Vec<&str> = items.iter().map(|item| item.0).collect();
    if NameIndex::new(&converted).has_repeated() {
        return refuse("argument", FUNCTION);
    }

    items
        .into_iter()
        .map(|(name, column_type)| Ok((name, type_mapping(column_type)?)))
        .collect()
}

/// The engine converts in one way, which is the `en-US` form of numbers and ISO dates. Without
/// a culture M uses the reader's, which the text of a query cannot tell.
fn check_culture(expression: &Expr) -> Outcome<()> {
    let name = match expression.read() {
        Kind::Null => return Ok(()),
        Kind::Text(name) if name.eq_ignore_ascii_case(CULTURE) => return Ok(()),
        Kind::Text(name) => name,
        Kind::Logical(_)
        | Kind::Number(_)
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
        | Kind::Type(_)
        | Kind::Error(_) => expression.function_name(),
    };

    refuse("culture", name)
}
