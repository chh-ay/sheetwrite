//! Maps the bindings after the typed source to plan steps. The engine runs each step on a table
//! without rows, so an imported plan is one it accepts. The columns of a plan step never depend
//! on the rows.

use super::arguments::{
    column_pairs, conversions, identifier, is_number, name_or_names, names, pairs, text,
    type_mapping, Conversion,
};
use super::{
    refuse, ColumnBudget, ColumnIds, Outcome, Refusal, COLUMN_COUNT_MAX, NUMBER_TYPE_LOSS,
};
use crate::column::{Batch, Column};
use crate::execute::apply_step;
use crate::name_key::NameIndex;
use crate::plan::{
    Aggregate, AggregateOp, ColumnType, CompareOp, ErrorPolicy, JoinKind, Limits, Literal,
    OutputColumn, Plan, Predicate, Step,
};
use crate::power_query::syntax::{Expr, Junction, Kind};
use crate::power_query::{join_form, JoinForm, LEFT_ROW, MATCHES, RIGHT_ROW};

const JOIN_KINDS: [JoinKind; 8] = [
    JoinKind::Inner,
    JoinKind::Left,
    JoinKind::Right,
    JoinKind::Full,
    JoinKind::LeftSemi,
    JoinKind::RightSemi,
    JoinKind::LeftAnti,
    JoinKind::RightAnti,
];

struct Joined<'a> {
    left_names: Vec<&'a str>,
    input: &'a str,
    right_names: Vec<&'a str>,
    join: JoinKind,
}

impl<'a> Joined<'a> {
    fn both(
        left_keys: &'a Expr,
        right: &'a Expr,
        right_keys: &'a Expr,
        kind: &'a Expr,
    ) -> Outcome<Self> {
        const FUNCTION: &str = "Table.Join";

        let (Some(input), Some(kind_name), Some(left_names), Some(right_names)) = (
            identifier(right),
            identifier(kind),
            name_or_names(left_keys),
            name_or_names(right_keys),
        ) else {
            return refuse("step", FUNCTION);
        };
        let Some(join) = join_of(JoinForm::Both(kind_name)) else {
            return refuse("step", kind_name);
        };

        Ok(Self {
            left_names,
            input,
            right_names,
            join,
        })
    }

    /// The previous binding is the table it keeps or the other one.
    fn filtering(arguments: &'a [Expr], previous: &str) -> Outcome<Self> {
        const FUNCTION: &str = "Table.NestedJoin";

        let [kept, kept_keys, other, other_keys, matches, kind, ..] = arguments else {
            return refuse("step", FUNCTION);
        };
        let (Some(kept_name), Some(other_name), Some(kind_name), Some(MATCHES)) = (
            identifier(indexed_table(kept, LEFT_ROW)?),
            identifier(other),
            identifier(kind),
            text(matches),
        ) else {
            return refuse("step", FUNCTION);
        };
        let (Some(kept_names), Some(other_names)) = (names(kept_keys), names(other_keys)) else {
            return refuse("step", FUNCTION);
        };

        let (input, join, left_names, right_names) = if kept_name == previous {
            let join = join_of(JoinForm::KeepsLeft(kind_name));
            (other_name, join, kept_names, other_names)
        } else if other_name == previous {
            let join = join_of(JoinForm::KeepsRight(kind_name));
            (kept_name, join, other_names, kept_names)
        } else {
            return refuse("step", FUNCTION);
        };
        let Some(found) = join else {
            return refuse("step", kind_name);
        };

        Ok(Self {
            left_names,
            input,
            right_names,
            join: found,
        })
    }
}

fn join_of(form: JoinForm<'_>) -> Option<JoinKind> {
    JOIN_KINDS.into_iter().find(|join| join_form(*join) == form)
}

struct LabelledAggregate {
    aggregate: Aggregate,
    label: Option<ColumnType>,
}

pub(super) struct Builder<'a> {
    /// The query's own bindings, which hide other queries of the same name.
    pub locals: Vec<&'a str>,
    pub inputs: &'a [(String, Batch)],
    pub limits: Limits,
    pub budget: &'a ColumnBudget,
    pub ids: ColumnIds,
    pub table: Batch,
    pub steps: Plan,
    pub losses: Vec<(usize, &'static str)>,
}

impl Builder<'_> {
    pub(super) fn binding(&mut self, expression: &Expr, previous: &str) -> Outcome<()> {
        let Some((function, [input, rest @ ..])) = expression.call() else {
            return refuse("step", expression.function_name());
        };

        // These three wrap the call that reads the previous binding.
        match function {
            "Table.RemoveColumns" if input.function_name() == "Table.Sort" => {
                return self.sorted_join(input, rest, previous);
            }
            "Table.Sort" => return self.sorted_group(input, rest, previous),
            "Table.ReplaceErrorValues" => return self.replaced_errors(input, rest, previous),
            _ => {}
        }

        if identifier(input) != Some(previous) {
            return refuse("step", function);
        }
        match (function, rest) {
            ("Table.SelectRows", [each, ..]) => {
                let predicate = self.condition(each)?;
                self.push(Step::Filter { predicate }, function)
            }
            ("Table.SelectColumns", [list, ..]) => {
                let columns = self.columns(name_or_names(list), function)?;
                self.push(Step::Select { columns }, function)
            }
            ("Table.RemoveColumns", [list, ..]) => {
                let listed = name_or_names(list);
                // M raises an error, but takes a repeated name in `Table.UnpivotOtherColumns`.
                if listed.as_deref().is_some_and(is_repeated) {
                    return refuse("argument", function);
                }
                let columns = self.other_columns(listed, function)?;
                self.push(Step::Select { columns }, function)
            }
            ("Table.RenameColumns", [renames, ..]) => self.rename(renames, function),
            ("Table.TransformColumnTypes", arguments) => {
                self.change_types(conversions(arguments)?, &[])
            }
            ("Table.Join", [left_keys, right, right_keys, kind, ..]) => {
                self.join(&Joined::both(left_keys, right, right_keys, kind)?, function)
            }
            ("Table.Group", [keys, aggregates, ..]) => {
                self.group(keys, aggregates)?;
                Ok(())
            }
            ("Table.Unpivot", [list, attribute, value, ..]) => {
                let columns = self.columns(names(list), function)?;
                self.unpivot(columns, [attribute, value], function)
            }
            ("Table.UnpivotOtherColumns", [list, attribute, value, ..]) => {
                let columns = self.other_columns(names(list), function)?;
                self.unpivot(columns, [attribute, value], function)
            }
            _ => refuse("step", function),
        }
    }

    fn push(&mut self, step: Step, function: &str) -> Outcome<()> {
        if self.steps.len() >= self.limits.max_steps {
            return refuse("limit", function);
        }

        let table = std::mem::take(&mut self.table);
        self.table =
            apply_step(table, &step, self.inputs, &self.limits).map_err(|issue| Refusal {
                reason: "plan",
                detail: format!("{function}: {}", issue.code),
            })?;
        self.budget.spend(self.table.columns().len())?;
        if self.table.columns().len() > usize::from(COLUMN_COUNT_MAX) {
            return refuse("limit", function);
        }

        self.steps.push(step);
        Ok(())
    }

    fn column(&self, name: &str) -> Outcome<&Column> {
        self.budget.spend(self.table.columns().len())?;
        find_column(&self.table, name)
    }

    fn column_id(&self, name: &str) -> Outcome<String> {
        self.column(name).map(|column| column.id().to_owned())
    }

    fn columns(&self, listed: Option<Vec<&str>>, function: &str) -> Outcome<Vec<String>> {
        let Some(list) = listed else {
            return refuse("step", function);
        };

        list.into_iter().map(|name| self.column_id(name)).collect()
    }

    fn other_columns(&self, listed: Option<Vec<&str>>, function: &str) -> Outcome<Vec<String>> {
        let excluded = self.columns(listed, function)?;
        let excluded_ids: Vec<&str> = excluded.iter().map(String::as_str).collect();
        let index = NameIndex::new(&excluded_ids);

        Ok(self
            .table
            .columns()
            .iter()
            .map(Column::id)
            .filter(|id| !index.contains(id))
            .map(str::to_owned)
            .collect())
    }

    /// All renames read the names from before the step, so two columns can swap names.
    fn rename(&mut self, renames: &Expr, function: &str) -> Outcome<()> {
        let Some(renamed) = column_pairs(renames) else {
            return refuse("step", function);
        };
        let mut columns = Vec::with_capacity(renamed.len());
        for (old, new) in renamed {
            let Some(name) = text(new) else {
                return refuse("step", function);
            };
            columns.push((self.column_id(old)?, name.to_owned()));
        }

        self.push(Step::Rename { columns }, function)
    }

    fn change_types(
        &mut self,
        conversions: Vec<Conversion<'_>>,
        null_on_error: &[&str],
    ) -> Outcome<()> {
        let null_columns = NameIndex::new(null_on_error);
        for (name, mapping) in conversions {
            let step = Step::ChangeType {
                column: self.column_id(name)?,
                column_type: mapping.column_type,
                on_error: if null_columns.contains(name) {
                    ErrorPolicy::Null
                } else {
                    ErrorPolicy::Error
                },
            };
            if !mapping.is_exact {
                self.losses.push((self.steps.len(), NUMBER_TYPE_LOSS));
            }
            self.push(step, "Table.TransformColumnTypes")?;
        }

        Ok(())
    }

    /// The plan can only turn errors of the converted columns to null.
    fn replaced_errors(&mut self, input: &Expr, rest: &[Expr], previous: &str) -> Outcome<()> {
        const FUNCTION: &str = "Table.ReplaceErrorValues";

        let Some([table, conversion @ ..]) = input.call_of("Table.TransformColumnTypes") else {
            return refuse("step", FUNCTION);
        };
        let replacements = rest.first().and_then(column_pairs);
        let (Some(replaced), Some(previous_name)) = (replacements, identifier(table)) else {
            return refuse("step", FUNCTION);
        };
        if previous_name != previous {
            return refuse("step", FUNCTION);
        }

        let converted = conversions(conversion)?;
        let converted_names: Vec<&str> = converted.iter().map(|entry| entry.0).collect();
        let index = NameIndex::new(&converted_names);
        let mut null_columns = Vec::with_capacity(replaced.len());
        for (name, value) in replaced {
            if !matches!(value.read(), Kind::Null) || !index.contains(name) {
                return refuse("argument", FUNCTION);
            }
            null_columns.push(name);
        }
        if is_repeated(&null_columns) {
            return refuse("argument", FUNCTION);
        }

        self.change_types(converted, &null_columns)
    }

    fn join(&mut self, joined: &Joined<'_>, function: &str) -> Outcome<()> {
        let Joined {
            left_names,
            input,
            right_names,
            join,
        } = joined;
        if self.locals.contains(input) || left_names.len() != right_names.len() {
            return refuse("step", function);
        }
        let Some((_, right)) = self.inputs.iter().find(|entry| entry.0 == *input) else {
            return refuse("dependency", input);
        };

        let mut keys = Vec::with_capacity(left_names.len());
        for (left_name, right_name) in left_names.iter().zip(right_names) {
            self.budget.spend(right.columns().len())?;
            keys.push((
                self.column_id(left_name)?,
                find_column(right, right_name)?.id().to_owned(),
            ));
        }

        let step = Step::Join {
            input: (*input).to_owned(),
            keys,
            join: *join,
        };
        self.push(step, function)
    }

    /// A join as export writes it, sorted into the engine's order with helper columns.
    fn sorted_join(&mut self, sorted: &Expr, removed: &[Expr], previous: &str) -> Outcome<()> {
        let Some([table, order, ..]) = sorted.call_of("Table.Sort") else {
            return refuse("step", "Table.Sort");
        };

        let function = table.function_name();
        let (joined, row_columns, helpers) = if let Some(arguments) =
            table.call_of("Table.NestedJoin")
        {
            let joined = Joined::filtering(arguments, previous)?;
            (joined, [LEFT_ROW].as_slice(), [LEFT_ROW, MATCHES])
        } else {
            let Some([left, left_keys, right, right_keys, kind, ..]) = table.call_of("Table.Join")
            else {
                return refuse("step", "Table.Sort");
            };
            if identifier(indexed_table(left, LEFT_ROW)?) != Some(previous) {
                return refuse("step", function);
            }
            let other = indexed_table(right, RIGHT_ROW)?;
            let joined = Joined::both(left_keys, other, right_keys, kind)?;
            (
                joined,
                [LEFT_ROW, RIGHT_ROW].as_slice(),
                [LEFT_ROW, RIGHT_ROW],
            )
        };

        self.join(&joined, function)?;
        let keys = if joined.join.keeps_left() {
            &joined.left_names
        } else {
            &joined.right_names
        };
        let expected: Vec<&str> = keys.iter().chain(row_columns).copied().collect();
        if !is_ascending(order, &expected) {
            return refuse("argument", "Table.Sort");
        }
        if removed.first().and_then(names).as_deref() != Some(helpers.as_slice()) {
            return refuse("argument", "Table.RemoveColumns");
        }

        Ok(())
    }

    /// `Table.Sort` of a group by its keys in ascending order, which is the engine's order.
    fn sorted_group(&mut self, grouped: &Expr, order: &[Expr], previous: &str) -> Outcome<()> {
        const FUNCTION: &str = "Table.Sort";

        let Some([input, keys, aggregates, ..]) = grouped.call_of("Table.Group") else {
            return refuse("step", FUNCTION);
        };
        if identifier(input) != Some(previous) {
            return refuse("step", FUNCTION);
        }

        let key_names = self.group(keys, aggregates)?;
        if order
            .first()
            .is_some_and(|criteria| is_ascending(criteria, &key_names))
        {
            Ok(())
        } else {
            refuse("argument", FUNCTION)
        }
    }

    fn group<'e>(&mut self, keys: &'e Expr, aggregates: &Expr) -> Outcome<Vec<&'e str>> {
        const FUNCTION: &str = "Table.Group";

        let (Some(key_names), Kind::List(items)) = (name_or_names(keys), aggregates.read()) else {
            return refuse("step", FUNCTION);
        };
        let key_ids = self.columns(Some(key_names.clone()), FUNCTION)?;
        let mut folds = Vec::with_capacity(items.len());
        let mut labels = Vec::with_capacity(items.len());
        for item in items {
            let entry = self.aggregate(item)?;
            folds.push(entry.aggregate);
            labels.push(entry.label);
        }

        self.push(
            Step::Group {
                keys: key_ids,
                aggregates: folds,
            },
            FUNCTION,
        )?;

        // M only labels an aggregate with its type, it converts nothing. A label other than the
        // type the engine gives cannot be kept.
        let results = self.table.columns().iter().skip(key_names.len());
        if results.zip(&labels).all(|(column, label)| {
            label.is_none_or(|kind| kind == column.column_type() || kind == ColumnType::Mixed)
        }) {
            Ok(key_names)
        } else {
            refuse("argument", FUNCTION)
        }
    }

    fn aggregate(&mut self, item: &Expr) -> Outcome<LabelledAggregate> {
        const FUNCTION: &str = "Table.Group";

        let Kind::List(parts) = item.read() else {
            return refuse("step", FUNCTION);
        };
        let [label, each, declared @ ..] = parts.as_slice() else {
            return refuse("step", FUNCTION);
        };
        let (Some(name), Kind::Each(body)) = (text(label), each.read()) else {
            return refuse("step", FUNCTION);
        };
        let Some((fold, [argument, ..])) = body.call() else {
            return refuse("aggregate", body.function_name());
        };
        let op = match fold {
            "Table.RowCount" => AggregateOp::CountRows,
            "List.NonNullCount" => AggregateOp::Count,
            "List.Sum" => AggregateOp::Sum,
            "List.Average" => AggregateOp::Average,
            "List.Min" => AggregateOp::Min,
            "List.Max" => AggregateOp::Max,
            _ => return refuse("aggregate", fold),
        };
        let column = match (op, argument.read()) {
            (AggregateOp::CountRows, Kind::Identifier(rows)) if rows == "_" => None,
            (
                AggregateOp::Count
                | AggregateOp::Sum
                | AggregateOp::Average
                | AggregateOp::Min
                | AggregateOp::Max,
                Kind::Field(None, field),
            ) => Some(self.column_id(field)?),
            _ => return refuse("aggregate", fold),
        };
        let declared_type = declared.first().map(type_mapping).transpose()?;

        Ok(LabelledAggregate {
            aggregate: Aggregate {
                id: self.ids.fresh(name, self.budget)?,
                name: name.to_owned(),
                op,
                column,
            },
            label: declared_type.map(|mapping| mapping.column_type),
        })
    }

    fn unpivot(&mut self, columns: Vec<String>, made: [&Expr; 2], function: &str) -> Outcome<()> {
        let [Some(attribute), Some(value)] = made.map(text) else {
            return refuse("step", function);
        };
        let step = Step::Unpivot {
            columns,
            attribute: self.output(attribute)?,
            value: self.output(value)?,
        };
        self.push(step, function)
    }

    fn output(&mut self, name: &str) -> Outcome<OutputColumn> {
        Ok(OutputColumn {
            id: self.ids.fresh(name, self.budget)?,
            name: name.to_owned(),
        })
    }

    /// Sheetwrite 0.8 exports `each (condition) = true`; only true selects a row either way.
    fn condition(&self, each: &Expr) -> Outcome<Predicate> {
        let Kind::Each(body) = each.read() else {
            return refuse("expression", "Table.SelectRows");
        };

        if let Kind::Compare(CompareOp::Eq, inner, value) = body.read() {
            let is_wrapped = matches!(value.read(), Kind::Logical(true))
                && !matches!(inner.read(), Kind::Field(None, _));
            if is_wrapped {
                return self.predicate(inner);
            }
        }

        self.predicate(body)
    }

    fn predicate(&self, expression: &Expr) -> Outcome<Predicate> {
        Ok(match expression.read() {
            Kind::Junction(junction, operands) => return self.junction(*junction, operands),
            Kind::Not(inner) => Predicate::Not {
                predicate: Box::new(self.predicate(inner)?),
            },
            Kind::Compare(op, left, right) => return self.comparison(*op, left, right),
            Kind::Field(None, name) => Predicate::IsTrue {
                column: self.column_id(name)?,
            },
            Kind::Call(..) => return self.text_contains(expression),
            Kind::Logical(true) => Predicate::And {
                predicates: Vec::new(),
            },
            Kind::Logical(false) => Predicate::Or {
                predicates: Vec::new(),
            },
            Kind::Null
            | Kind::Number(_)
            | Kind::Text(_)
            | Kind::Identifier(_)
            | Kind::List(_)
            | Kind::Record(_)
            | Kind::Field(..)
            | Kind::Item(..)
            | Kind::Each(_)
            | Kind::Let(..)
            | Kind::Negate(_)
            | Kind::Arithmetic(..)
            | Kind::Type(_)
            | Kind::Error(_) => return refuse("expression", "condition"),
        })
    }

    fn junction(&self, junction: Junction, operands: &[Expr]) -> Outcome<Predicate> {
        let mut predicates = Vec::with_capacity(operands.len());
        for operand in operands {
            match (junction, self.predicate(operand)?) {
                (Junction::And, Predicate::And { predicates: inner })
                | (Junction::Or, Predicate::Or { predicates: inner })
                    if !inner.is_empty() =>
                {
                    predicates.extend(inner);
                }
                (_, other) => predicates.push(other),
            }
        }

        Ok(match junction {
            Junction::And => Predicate::And { predicates },
            Junction::Or => Predicate::Or { predicates },
        })
    }

    fn text_contains(&self, expression: &Expr) -> Outcome<Predicate> {
        const FUNCTION: &str = "Text.Contains";

        let Some([target, needle, ..]) = expression.call_of(FUNCTION) else {
            return refuse("expression", expression.function_name());
        };
        let (Kind::Field(None, name), Some(part)) = (target.read(), text(needle)) else {
            return refuse("expression", FUNCTION);
        };

        Ok(Predicate::Contains {
            column: self.column_id(name)?,
            text: part.to_owned(),
        })
    }

    fn comparison(&self, written: CompareOp, left: &Expr, right: &Expr) -> Outcome<Predicate> {
        let (name, operand, op) = match (left.read(), right.read()) {
            (Kind::Field(None, name), _) => (name, right, written),
            (_, Kind::Field(None, name)) => (name, left, mirrored(written)),
            _ => return refuse("expression", "comparison"),
        };
        let Some(value) = literal(operand) else {
            return refuse("expression", "comparison value");
        };
        let column = self.column_id(name)?;

        Ok(match (op, value) {
            (CompareOp::Eq, Literal::Null) => Predicate::IsNull { column },
            (CompareOp::Neq, Literal::Null) => Predicate::Not {
                predicate: Box::new(Predicate::IsNull { column }),
            },
            (_, other) => Predicate::Compare {
                column,
                op,
                value: other,
            },
        })
    }
}

fn find_column<'a>(table: &'a Batch, name: &str) -> Outcome<&'a Column> {
    table
        .columns()
        .iter()
        .find(|column| column.name() == name)
        .map_or_else(|| refuse("column", name), Ok)
}

fn indexed_table<'a>(expression: &'a Expr, helper: &str) -> Outcome<&'a Expr> {
    const FUNCTION: &str = "Table.AddIndexColumn";

    let Some([table, name, initial, increment, ..]) = expression.call_of(FUNCTION) else {
        return refuse("step", FUNCTION);
    };
    if text(name) != Some(helper) || !is_number(initial, 0.0) || !is_number(increment, 1.0) {
        return refuse("step", FUNCTION);
    }

    Ok(table)
}

fn is_ascending(criteria: &Expr, expected: &[&str]) -> bool {
    pairs(criteria).is_some_and(|items| {
        items.len() == expected.len()
            && items.iter().zip(expected).all(|((name, order), column)| {
                text(name) == Some(*column) && identifier(order) == Some("Order.Ascending")
            })
    })
}

fn is_repeated(names: &[&str]) -> bool {
    NameIndex::new(names).has_repeated()
}

const fn mirrored(op: CompareOp) -> CompareOp {
    match op {
        CompareOp::Lt => CompareOp::Gt,
        CompareOp::Lte => CompareOp::Gte,
        CompareOp::Gt => CompareOp::Lt,
        CompareOp::Gte => CompareOp::Lte,
        CompareOp::Eq | CompareOp::Neq => op,
    }
}

fn literal(expression: &Expr) -> Option<Literal> {
    Some(match expression.read() {
        Kind::Null => Literal::Null,
        Kind::Logical(value) => Literal::Logical(*value),
        Kind::Number(value) => Literal::Number(*value),
        Kind::Negate(inner) => {
            let Kind::Number(value) = inner.read() else {
                return None;
            };
            Literal::Number(-value)
        }
        Kind::Text(value) => Literal::Text(value.clone()),
        Kind::Identifier(_)
        | Kind::List(_)
        | Kind::Record(_)
        | Kind::Field(..)
        | Kind::Item(..)
        | Kind::Call(..)
        | Kind::Each(_)
        | Kind::Let(..)
        | Kind::Not(_)
        | Kind::Compare(..)
        | Kind::Junction(..)
        | Kind::Arithmetic(..)
        | Kind::Type(_)
        | Kind::Error(_) => return None,
    })
}
