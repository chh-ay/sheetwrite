//! One row for each function: how it takes its arguments, what it gives and when it changes. Whoever
//! asks one of these about a function reads its row and keeps no list of names.
//!
//! What a function calculates doesn't belong here, and neither does a rule that only one function
//! has. Its handler says that, with Excel's example.

use crate::families::Module;

pub(super) struct Function {
    pub(super) name: &'static str,
    pub(super) spelled: Spelled,
    pub(super) takes: Arguments,
    pub(super) gives: Gives,
    pub(super) changes_with: ChangesWith,
    pub(super) old_excel: OldExcel,
    /// `None` for the core module, which is always loaded.
    pub(super) module: Option<Module>,
}

/// How a file writes the name.
pub(super) enum Spelled {
    Plain,
    /// With `_xlfn.` in front.
    Future,
    /// With `_xlfn._xlws.` in front.
    FutureOfSheet,
}

pub(super) struct Arguments {
    pub(super) required: u8,
    /// By place. A call may have fewer, down to `required`.
    pub(super) first: &'static [Argument],
    /// Again and again behind `first`, as one group: SWITCH repeats a value and its result.
    pub(super) repeated: &'static [Argument],
    pub(super) last: Last,
}

/// The argument behind all others.
pub(super) enum Last {
    None,
    /// The function of MAP.
    Required(Argument),
    /// The default of SWITCH: there when it completes no group.
    Optional(Argument),
}

pub(super) enum Argument {
    /// An array runs the call once for each element.
    OneValue {
        read: Read,
        range: Range,
    },
    /// Cells by the rule for cells, typed values by the rule for values.
    List {
        errors: Errors,
        areas: Areas,
        empty: EmptyList,
        logical: Logical,
    },
    /// The block as it is.
    Array,
    /// The place. Excel refuses a value when it is typed.
    Reference {
        areas: Areas,
    },
    /// What the call cuts its result from: a reference stays one.
    Source {
        areas: Areas,
    },
    /// Calculated only if it is chosen, and passed on as it is. Left empty it gives an empty value.
    Branch,
    Function,
}

/// Only what is done before the handler runs, which makes a number or a text of the value.
pub(super) enum Read {
    /// An error ends the call.
    Value { logical: Logical, empty: Empty },
    /// An error is a value and an empty cell stays empty, as for ISBLANK.
    AsIs,
}

#[derive(PartialEq)]
pub(super) enum Range {
    Lifts,
    /// `=EDATE(C1:C2,1)` is one `#VALUE!`.
    Refused,
}

#[derive(PartialEq)]
pub(super) enum Logical {
    Counts,
    Refused,
}

/// What an argument is that is left empty, as the second of `=LEFT("ab",)`.
#[derive(PartialEq)]
pub(super) enum Empty {
    Zero,
    NotAvailable,
}

/// The same for a list, as in `=IRR(,0.1)`.
#[derive(PartialEq)]
pub(super) enum EmptyList {
    Counts,
}

pub(super) enum Errors {
    End,
    /// COUNTA counts them.
    Kept,
}

/// Each takes the ones before it, too.
pub(super) enum Areas {
    One,
    Union,
    /// The same area on several sheets, as `Sheet1:Sheet3!A1`.
    Sheets,
}

pub(super) enum Gives {
    OneValue,
    /// Whatever the chosen branch is, a reference included.
    Branch,
    PartOfSource,
    Array {
        size: SizeOf,
    },
}

pub(super) enum SizeOf {
    /// As large as the first argument.
    First,
    /// As large as the largest of the arrays.
    Largest,
}

pub(super) enum ChangesWith {
    Arguments,
    /// SUBTOTAL and AGGREGATE: hiding a row changes the result, too, and another one of the two
    /// leaves out the cell of this one.
    Subtotal,
}

/// How an Excel without dynamic arrays reads the arguments.
pub(super) enum OldExcel {
    AsItsArguments,
    /// Each range of SUBTOTAL as a range.
    EachRange,
}

const VALUE: Argument = Argument::OneValue {
    read: Read::Value {
        logical: Logical::Counts,
        empty: Empty::Zero,
    },
    range: Range::Lifts,
};

const AS_IS: Argument = Argument::OneValue {
    read: Read::AsIs,
    range: Range::Lifts,
};

const TOOL_PAK: Argument = Argument::OneValue {
    read: Read::Value {
        logical: Logical::Refused,
        empty: Empty::NotAvailable,
    },
    range: Range::Refused,
};

impl Arguments {
    /// A fixed number of places, of which a call may leave out those behind `required`.
    const fn places(required: u8, first: &'static [Argument]) -> Self {
        Self {
            required,
            first,
            repeated: &[],
            last: Last::None,
        }
    }

    /// The most a call can have, or `None` without a limit but Excel's own.
    pub(super) fn most(&self) -> Option<usize> {
        let last = match self.last {
            Last::None => 0,
            Last::Required(_) | Last::Optional(_) => 1,
        };
        self.repeated.is_empty().then(|| self.first.len() + last)
    }

    /// The argument at `index` of a call with `count` of them.
    pub(super) fn at(&self, index: usize, count: usize) -> Option<&Argument> {
        let is_last = index + 1 == count;
        match &self.last {
            Last::Required(argument) if is_last => return Some(argument),
            Last::Optional(argument) if is_last && !self.completes_group(count) => {
                return Some(argument);
            }
            Last::None | Last::Required(_) | Last::Optional(_) => {}
        }

        self.first.get(index).or_else(|| {
            let behind = index.checked_sub(self.first.len())?;
            self.repeated.get(behind.checked_rem(self.repeated.len())?)
        })
    }

    fn completes_group(&self, count: usize) -> bool {
        count
            .saturating_sub(self.first.len())
            .checked_rem(self.repeated.len())
            == Some(0)
    }
}

pub(super) const ROWS: &[Function] = &[
    Function {
        name: "CELL",
        spelled: Spelled::Plain,
        takes: Arguments::places(1, &[VALUE, Argument::Reference { areas: Areas::One }]),
        gives: Gives::OneValue,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
    Function {
        name: "COUNTA",
        spelled: Spelled::Plain,
        takes: Arguments {
            required: 1,
            first: &[],
            repeated: &[Argument::List {
                errors: Errors::Kept,
                areas: Areas::Sheets,
                empty: EmptyList::Counts,
                logical: Logical::Counts,
            }],
            last: Last::None,
        },
        gives: Gives::OneValue,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
    Function {
        name: "EDATE",
        spelled: Spelled::Plain,
        takes: Arguments::places(2, &[TOOL_PAK, TOOL_PAK]),
        gives: Gives::OneValue,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: Some(Module::Dates),
    },
    Function {
        name: "GCD",
        spelled: Spelled::Plain,
        takes: Arguments {
            required: 1,
            first: &[],
            repeated: &[Argument::List {
                errors: Errors::End,
                areas: Areas::One,
                empty: EmptyList::Counts,
                logical: Logical::Refused,
            }],
            last: Last::None,
        },
        gives: Gives::OneValue,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: Some(Module::Math),
    },
    Function {
        name: "IF",
        spelled: Spelled::Plain,
        takes: Arguments::places(2, &[VALUE, Argument::Branch, Argument::Branch]),
        gives: Gives::Branch,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
    Function {
        name: "INDEX",
        spelled: Spelled::Plain,
        takes: Arguments::places(
            2,
            &[
                Argument::Source {
                    areas: Areas::Union,
                },
                VALUE,
                VALUE,
                VALUE,
            ],
        ),
        gives: Gives::PartOfSource,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
    Function {
        name: "ISBLANK",
        spelled: Spelled::Plain,
        takes: Arguments::places(1, &[AS_IS]),
        gives: Gives::OneValue,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
    Function {
        name: "LEFT",
        spelled: Spelled::Plain,
        takes: Arguments::places(1, &[VALUE, VALUE]),
        gives: Gives::OneValue,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
    Function {
        name: "MAP",
        spelled: Spelled::Future,
        takes: Arguments {
            required: 2,
            first: &[],
            repeated: &[Argument::Array],
            last: Last::Required(Argument::Function),
        },
        gives: Gives::Array {
            size: SizeOf::Largest,
        },
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: Some(Module::Lambda),
    },
    Function {
        name: "SORT",
        spelled: Spelled::FutureOfSheet,
        takes: Arguments::places(
            1,
            &[Argument::Array, Argument::Array, Argument::Array, VALUE],
        ),
        gives: Gives::Array {
            size: SizeOf::First,
        },
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: Some(Module::Array),
    },
    Function {
        name: "SUBTOTAL",
        spelled: Spelled::Plain,
        takes: Arguments {
            required: 2,
            first: &[VALUE],
            repeated: &[Argument::Reference {
                areas: Areas::Union,
            }],
            last: Last::None,
        },
        gives: Gives::OneValue,
        changes_with: ChangesWith::Subtotal,
        old_excel: OldExcel::EachRange,
        module: None,
    },
    Function {
        name: "SWITCH",
        spelled: Spelled::Future,
        takes: Arguments {
            required: 3,
            first: &[VALUE],
            repeated: &[VALUE, Argument::Branch],
            last: Last::Optional(Argument::Branch),
        },
        gives: Gives::Branch,
        changes_with: ChangesWith::Arguments,
        old_excel: OldExcel::AsItsArguments,
        module: None,
    },
];

mod tests {
    use super::*;
    use crate::calc::signatures::{signature_of, UNBOUNDED};
    use crate::calc::{is_left_out_when_empty, lookup_func, needs_list_values, value_args};
    use crate::formula_xlsx::prefixes::future_prefix;

    /// Each line names a place where a row and today's lists say different things.
    #[test]
    fn rows_say_what_the_lists_say() {
        const COUNT: usize = 5;
        let difference = |place: &str, what: &str, today: bool, by_row: bool| {
            (today != by_row).then(|| format!("{place}: {what} {today}, row {by_row}"))
        };
        let mut differences = Vec::new();

        for row in ROWS {
            let func = lookup_func(row.name).expect(row.name);
            let lifted = value_args(func);
            let count = row.takes.most().unwrap_or(COUNT);

            for index in 0..count {
                let place = format!("{} {index}", row.name);
                let argument = row.takes.at(index, count).expect(row.name);
                let is_one_value = matches!(argument, Argument::OneValue { .. });
                let is_left_out = is_left_out_when_empty(func, index);
                let refuses_empty = needs_list_values(func);

                differences.extend(
                    [
                        difference(&place, "takes one value", lifted.takes(index), is_one_value),
                        difference(&place, "left out when empty", is_left_out, false),
                        difference(&place, "refuses an empty list", refuses_empty, false),
                    ]
                    .into_iter()
                    .flatten(),
                );
            }

            let least = usize::from(row.takes.required);
            assert!(row.takes.at(least - 1, least).is_some(), "{}", row.name);
        }

        assert_eq!(
            differences,
            [
                "IF 0: takes one value false, row true",
                "SORT 3: takes one value false, row true",
                "SWITCH 0: takes one value false, row true",
                "SWITCH 1: takes one value false, row true",
                "SWITCH 3: takes one value false, row true",
            ]
        );
    }

    /// The inventory was made from Excel's own list of functions.
    #[test]
    fn rows_agree_with_excels_inventory() {
        for row in ROWS {
            let name = row.name;
            let inventory = signature_of(lookup_func(name).expect(name));
            assert_eq!(row.takes.required, inventory.min, "{name}: fewest");

            let most = (inventory.max != UNBOUNDED).then_some(usize::from(inventory.max));
            assert_eq!(row.takes.most(), most, "{name}: most");

            let count = most.unwrap_or_else(|| usize::from(inventory.min) + 2);
            for index in 0..count {
                let is_reference =
                    matches!(row.takes.at(index, count), Some(Argument::Reference { .. }));
                let refuses_value = inventory.refuses_value(index);
                assert_eq!(is_reference, refuses_value, "{name} {index}: a typed value");
            }
        }
    }

    #[test]
    fn rows_spell_names_as_files_do() {
        for row in ROWS {
            let prefix = match row.spelled {
                Spelled::Plain => "",
                Spelled::Future => "_xlfn.",
                Spelled::FutureOfSheet => "_xlfn._xlws.",
            };
            assert_eq!(future_prefix(row.name), prefix, "{}", row.name);
        }
    }

    #[test]
    fn the_default_of_switch_completes_no_group() {
        let switch = ROWS
            .iter()
            .find(|row| row.name == "SWITCH")
            .expect("SWITCH");
        let is_branch = |count: usize| -> Vec<bool> {
            (0..count)
                .map(|index| matches!(switch.takes.at(index, count), Some(Argument::Branch)))
                .collect()
        };

        assert_eq!(is_branch(3), [false, false, true]);
        assert_eq!(is_branch(4), [false, false, true, true]);
        assert_eq!(is_branch(5), [false, false, true, false, true]);
    }

    #[test]
    fn rows_are_sorted_by_name() {
        assert!(ROWS.is_sorted_by_key(|row| row.name));
    }
}
