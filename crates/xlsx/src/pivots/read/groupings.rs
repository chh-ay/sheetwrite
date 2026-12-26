//! Groupings of a field, and the value that each item of a grouped field stands for.

use sheetwrite_base::name_key;
use sheetwrite_document::{
    CellText, FiniteNumber, GroupedDayCount, PivotCaption, PivotDateGroups, PivotDatePart,
    PivotGroupWidth, PivotGrouping, PivotNamedGroup, PivotNamedGroups, PivotNumberGroups,
    ScalarValue,
};

use super::fields::{items, numbered};
use super::Read;
use crate::pivots::cache::{FieldGroup, FileCache, FileItem, FileRanges};
use crate::pivots::grouped_items::keys_of;
use crate::pivots::PivotObstacle;

impl FieldGroup {
    /// The element is also there for a field that others group.
    pub(super) const fn is_grouping(&self) -> bool {
        self.ranges.is_some() || !self.members.is_empty()
    }
}

/// What each item of a field stands for, by its place in the cache.
pub(super) type ItemValues = Vec<FileItem>;

pub(super) struct GroupedField {
    pub grouping: PivotGrouping,
    pub items: ItemValues,
}

pub(super) fn read_grouping(group: &FieldGroup, base_items: &[FileItem]) -> Read<GroupedField> {
    let Some(ranges) = &group.ranges else {
        return read_named_groups(group, base_items);
    };

    let keys = keys_of(ranges).ok_or(PivotObstacle::TooLarge)?;
    let is_as_listed = keys.len() == group.items.len();
    let listed = keys.into_iter().filter(|_| is_as_listed);
    let values = listed.map(|key| FiniteNumber::new(key).map(ScalarValue::Number));
    let grouping = ranges.grouping().ok_or(PivotObstacle::UnknownGrouping)?;
    Ok(GroupedField {
        grouping,
        items: values.collect(),
    })
}

impl FileRanges {
    fn grouping(&self) -> Option<PivotGrouping> {
        let start = bound(self.first, self.is_first_automatic)?;
        let end = bound(self.last, self.is_last_automatic)?;
        let Some(part) = self.part else {
            return Some(PivotGrouping::Numbers(PivotNumberGroups {
                width: PivotGroupWidth::new(self.width)?,
                start,
                end,
            }));
        };

        let day_count = whole_day_count(self.width)?;
        let has_runs = day_count.get() > 1;
        if has_runs && part != PivotDatePart::Day {
            return None;
        }

        Some(PivotGrouping::Dates(PivotDateGroups {
            part,
            day_count: has_runs.then_some(day_count),
            start,
            end,
        }))
    }
}

/// `Some(None)` for a bound that follows the data.
#[expect(clippy::option_option, reason = "an automatic bound isn't a wrong one")]
fn bound(number: f64, is_automatic: bool) -> Option<Option<FiniteNumber>> {
    if is_automatic {
        return Some(None);
    }

    FiniteNumber::new(number).map(Some)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a count outside the limits is refused before"
)]
fn whole_day_count(width: f64) -> Option<GroupedDayCount> {
    let is_a_count = width.fract() == 0.0 && (1.0..=f64::from(u16::MAX)).contains(&width);
    GroupedDayCount::new(is_a_count.then_some(width as u16)?)
}

/// A group with only one item that has its own text is that item, and no group.
fn read_named_groups(group: &FieldGroup, base_items: &[FileItem]) -> Read<GroupedField> {
    let unknown = PivotObstacle::UnknownGrouping;
    if group.members.len() != base_items.len() {
        return Err(unknown);
    }

    let mut members = vec![Vec::new(); group.items.len()];
    for (place, item) in group.members.iter().zip(base_items) {
        let own = place.and_then(|at| members.get_mut(at)).ok_or(unknown)?;
        own.push(item.clone().ok_or(unknown)?);
    }

    let mut groups = Vec::new();
    let mut stands_for = Vec::with_capacity(members.len());
    for (written, held) in group.items.iter().zip(members) {
        let label = written.as_ref().ok_or(unknown)?;
        if matches!(&*held, [only] if is_same_item(only, label)) {
            stands_for.push(held.into_iter().next());
            continue;
        }

        let name = shown_label(label);
        stands_for.push(CellText::new(&name).map(ScalarValue::Text));
        if !held.is_empty() {
            groups.push(PivotNamedGroup {
                name: PivotCaption::new(&name).ok_or(unknown)?,
                items: items(held)?,
            });
        }
    }

    let named = PivotNamedGroups::new(groups).ok_or(PivotObstacle::TooLarge)?;
    Ok(GroupedField {
        grouping: PivotGrouping::Items(named),
        items: stands_for,
    })
}

fn shown_label(label: &ScalarValue) -> String {
    match label {
        ScalarValue::Null => String::new(),
        ScalarValue::Logical(is_true) => String::from(if *is_true { "TRUE" } else { "FALSE" }),
        ScalarValue::Number(number) => number.get().to_string(),
        ScalarValue::Text(text) => text.as_str().to_owned(),
    }
}

fn is_same_item(one: &ScalarValue, other: &ScalarValue) -> bool {
    match (one, other) {
        (ScalarValue::Text(text), ScalarValue::Text(other_text)) => {
            name_key(text.as_str()) == name_key(other_text.as_str())
        }
        _ => one == other,
    }
}

/// The caption of the grouped field at `place`, `None` for the name that Excel gives by itself.
pub(super) fn own_caption(
    cache: &FileCache,
    place: usize,
    base: usize,
    grouping: &PivotGrouping,
) -> Option<PivotCaption> {
    let header = &cache.fields[base].name;
    let start = match grouping {
        PivotGrouping::Dates(dates) => format!("{} ({header})", dates.part.caption()),
        PivotGrouping::Numbers(_) => header.clone(),
        PivotGrouping::Items(_) => format!("{header}2"),
    };

    let earlier = &cache.fields[..place];
    let usual = numbered(&start, |name| {
        let key = name_key(name);
        earlier.iter().any(|field| name_key(&field.name) == key)
    });
    let name = &cache.fields[place].name;
    PivotCaption::new(name).filter(|_| *name != usual)
}
