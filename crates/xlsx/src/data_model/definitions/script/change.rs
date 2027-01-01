//! The script of an old model for other measures. A statement whose measure is as before keeps its
//! text, and so does one that nobody here can read.

use std::ops::Range;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_base::number_conversion::usize_from_u64;

use super::{
    dax_column, dax_table, enclosed, helpers_of_kpi, measure_statement, read_measure, statements,
    Defined, CREATE_KPI, CREATE_MEASURE,
};
use crate::data_model::definitions::server_objects::{
    write_hidden_default, write_measure, write_measure_properties, write_pivot_measure,
    write_pivot_measure_properties,
};
use crate::data_model::definitions::FormulaDefinition;
use crate::data_model::new_model::PivotMeasure;
use crate::error::Result;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::writer::{Element, OpenTag};

#[derive(Debug)]
pub(in crate::data_model) struct ChangedScript {
    pub(in crate::data_model) xml: String,
    /// The measures whose key performance indicator went with them.
    pub(in crate::data_model) lost_kpis: Vec<String>,
}

/// An element `Command`. Excel writes one for each measure, and one for a measure with its KPI.
#[derive(Debug, Default)]
struct Command {
    place: Range<usize>,
    /// Of its element `Text`.
    text_place: Range<usize>,
    script: String,
    /// With their places in `script`.
    statements: Vec<(Range<usize>, Statement)>,
}

#[derive(Debug, Default)]
struct OldScript {
    commands: Vec<Command>,
    /// Where another command can stand.
    commands_end: Option<usize>,
    /// Each `CalculationProperty` with the name that it's about, such as `[Total]`.
    properties: Vec<(Range<usize>, String)>,
    property_list: Option<Range<usize>>,
}

#[derive(Debug)]
enum Statement {
    Measure(FormulaDefinition),
    PivotMeasure(String),
    Kpi {
        measure: String,
        helpers: Vec<String>,
    },
    Other,
}

enum Fate {
    Stays,
    Becomes(String),
    Goes,
}

/// What happens to the statements of an old script.
#[derive(Default)]
struct Decisions<'s> {
    /// For each command, one for each of its statements.
    fates: Vec<Vec<Fate>>,
    /// The measures that a KPI which stays needs, in lower case.
    kept_helpers: FxHashSet<String>,
    removed: Vec<&'s str>,
    lost_kpis: Vec<String>,
}

/// The names in an old script. Excel finds a name in any case, so the sets have lower case.
#[derive(Default)]
struct Names<'s> {
    measures: FxHashSet<MeasureKey<'s>>,
    of_pivots: FxHashSet<String>,
    /// What statements that nobody here can read have in brackets.
    in_unread: FxHashSet<String>,
}

/// A replacement for a place of the old XML.
type Edit = (Range<usize>, String);
/// The table and the name.
type MeasureKey<'m> = (&'m str, &'m str);

fn key(measure: &FormulaDefinition) -> MeasureKey<'_> {
    (&measure.table, &measure.name)
}

/// `None` if the script can't be changed for these measures, so that the model has to be written
/// anew. `pivot_measures` are all that pivots need; those that the script has already stay.
pub(in crate::data_model) fn change_script(
    xml: &str,
    wanted: &[FormulaDefinition],
    pivot_measures: &[PivotMeasure],
) -> Result<Option<ChangedScript>> {
    let old = read_old(xml)?;
    let Some(commands_end) = old.commands_end else {
        return Ok(None);
    };
    let decisions = decide(&old.commands, wanted);
    let names = Names::of(&old.commands);
    let is_new = |one: &&FormulaDefinition| !names.measures.contains(&key(one));
    let new: Vec<_> = wanted.iter().filter(is_new).cloned().collect();
    let is_new_of_pivot = |one: &&PivotMeasure| !names.of_pivots.contains(&one.name.to_lowercase());
    let new_of_pivots: Vec<_> = pivot_measures
        .iter()
        .filter(is_new_of_pivot)
        .cloned()
        .collect();

    let mut new_names = new.iter().map(|one| one.name.to_lowercase());
    let is_taken = |name: &String| {
        [&names.of_pivots, &decisions.kept_helpers, &names.in_unread]
            .iter()
            .any(|taken| taken.contains(name))
    };
    let mut removed = decisions.removed.iter().map(|name| name.to_lowercase());
    let declares_prefix = new_of_pivots.is_empty() || xml.contains("xmlns:ddl300=");
    if !declares_prefix
        || new_names.any(|name| is_taken(&name))
        || removed.any(|name| names.in_unread.contains(&name))
    {
        return Ok(None);
    }

    let mut edits = old.edits(&decisions);
    if !(new.is_empty() && new_of_pivots.is_empty()) {
        let commands = children("Commands", |list| {
            for measure in &new {
                write_measure(list, measure);
            }
            for measure in &new_of_pivots {
                write_pivot_measure(list, measure);
            }
        });
        edits.push((commands_end..commands_end, commands));
        edits.push(old.with_properties(xml, &new, &new_of_pivots));
    }
    Ok(Some(ChangedScript {
        xml: with_edits(xml, edits),
        lost_kpis: decisions.lost_kpis,
    }))
}

fn all_statements(commands: &[Command]) -> impl Iterator<Item = &Statement> {
    let places = commands.iter().flat_map(|command| &command.statements);
    places.map(|(_, statement)| statement)
}

fn decide<'s>(commands: &'s [Command], wanted: &[FormulaDefinition]) -> Decisions<'s> {
    let by_key: FxHashMap<_, _> = wanted.iter().map(|one| (key(one), one)).collect();
    let mut staying = FxHashSet::default();
    for statement in all_statements(commands) {
        if let Statement::Measure(measure) = statement {
            if by_key.contains_key(&key(measure)) {
                staying.insert(measure.name.to_lowercase());
            }
        }
    }

    let mut decisions = Decisions::default();
    for statement in all_statements(commands) {
        if let Statement::Kpi { measure, helpers } = statement {
            if staying.contains(&measure.to_lowercase()) {
                let names = helpers.iter().map(|helper| helper.to_lowercase());
                decisions.kept_helpers.extend(names);
            } else {
                decisions.lost_kpis.push(measure.clone());
            }
        }
    }
    for command in commands {
        let mut fates = Vec::with_capacity(command.statements.len());
        for (_, statement) in &command.statements {
            fates.push(match statement {
                Statement::Measure(measure) => match by_key.get(&key(measure)) {
                    Some(one) if *one == measure => Fate::Stays,
                    Some(one) => Fate::Becomes(measure_statement(
                        &dax_table(&one.table),
                        &one.name,
                        &one.formula,
                    )),
                    None if decisions
                        .kept_helpers
                        .contains(&measure.name.to_lowercase()) =>
                    {
                        Fate::Stays
                    }
                    None => {
                        decisions.removed.push(&measure.name);
                        Fate::Goes
                    }
                },
                Statement::Kpi { measure, .. } if !staying.contains(&measure.to_lowercase()) => {
                    Fate::Goes
                }
                Statement::Kpi { .. } | Statement::PivotMeasure(_) | Statement::Other => {
                    Fate::Stays
                }
            });
        }
        decisions.fates.push(fates);
    }
    decisions
}

impl<'s> Names<'s> {
    fn of(commands: &'s [Command]) -> Self {
        let mut names = Self::default();
        for command in commands {
            for (place, statement) in &command.statements {
                match statement {
                    Statement::Measure(measure) => {
                        names.measures.insert(key(measure));
                    }
                    Statement::PivotMeasure(name) => {
                        names.of_pivots.insert(name.to_lowercase());
                    }
                    Statement::Kpi { .. } => {}
                    Statement::Other => names.note_brackets(&command.script[place.clone()]),
                }
            }
        }
        names
    }

    fn note_brackets(&mut self, mut text: &str) {
        while let Some(start) = text.find('[') {
            let Some((name, rest)) = enclosed(&text[start..], ']') else {
                return;
            };
            self.in_unread.insert(name.to_lowercase());
            text = rest;
        }
    }
}

impl Command {
    /// `None` if all its statements stay.
    fn edit(&self, fates: &[Fate]) -> Option<Edit> {
        let mut script = String::new();
        let mut copied_end = 0;
        for ((place, _), fate) in self.statements.iter().zip(fates) {
            let (text, end) = match fate {
                Fate::Stays => continue,
                Fate::Becomes(text) => (text.as_str(), place.end),
                Fate::Goes => {
                    let rest = &self.script[place.end..];
                    let after = rest.trim_start().strip_prefix(';').unwrap_or(rest);
                    ("", self.script.len() - after.len())
                }
            };
            script.push_str(&self.script[copied_end..place.start]);
            script.push_str(text);
            copied_end = end;
        }
        if copied_end == 0 {
            return None;
        }

        script.push_str(&self.script[copied_end..]);
        if statements(&script).next().is_none() {
            return Some((self.place.clone(), String::new()));
        }
        let mut text = String::new();
        OpenTag::new(&mut text, "Text").text(script.as_str());
        Some((self.text_place.clone(), text))
    }
}

impl OldScript {
    fn edits(&self, decisions: &Decisions<'_>) -> Vec<Edit> {
        let commands = self.commands.iter().zip(&decisions.fates);
        let mut edits: Vec<Edit> = commands
            .filter_map(|(command, fates)| command.edit(fates))
            .collect();
        let removed: FxHashSet<String> = decisions
            .removed
            .iter()
            .map(|name| dax_column(name))
            .collect();
        let properties = self.properties.iter();
        let of_removed = properties.filter(|(_, name)| removed.contains(name));
        edits.extend(of_removed.map(|(place, _)| (place.clone(), String::new())));
        edits
    }

    /// Where the properties of new measures go, and what goes there.
    fn with_properties(
        &self,
        xml: &str,
        new: &[FormulaDefinition],
        new_of_pivots: &[PivotMeasure],
    ) -> Edit {
        let open_end = self.property_list.clone().and_then(|list| {
            let end_tag = xml[list.clone()].rfind("</")?;
            Some(list.start + end_tag)
        });
        let write = |list: &mut Element<'_>| {
            write_measure_properties(list, new);
            if open_end.is_none() {
                write_hidden_default(list);
            }
            write_pivot_measure_properties(list, new_of_pivots);
        };
        if let Some(end) = open_end {
            return (end..end, children(PROPERTY_LIST, write));
        }

        let after_commands = || {
            let end_tag = "</Commands>";
            let end = self.commands_end.unwrap_or_default() + end_tag.len();
            end..end
        };
        let place = self.property_list.clone().unwrap_or_else(after_commands);
        let mut list = String::new();
        write(&mut OpenTag::new(&mut list, PROPERTY_LIST).content());
        (place, list)
    }
}

const PROPERTY_LIST: &str = "CalculationProperties";

fn with_edits(xml: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|(place, _)| place.start);
    let mut changed = String::with_capacity(xml.len());
    let mut copied_end = 0;
    for (place, text) in edits {
        changed.push_str(&xml[copied_end..place.start]);
        changed.push_str(&text);
        copied_end = place.end;
    }
    changed.push_str(&xml[copied_end..]);
    changed
}

/// What `write` puts into an element, without its tags.
fn children(name: &'static str, write: impl FnOnce(&mut Element<'_>)) -> String {
    let mut xml = String::new();
    write(&mut OpenTag::new(&mut xml, name).content());
    let start = name.len() + "<>".len();
    let end = xml.len() - name.len() - "</>".len();
    xml.truncate(end);
    xml.split_off(start)
}

fn read_old(xml: &str) -> Result<OldScript> {
    let mut reader = XmlReader::new(xml.as_bytes(), "xl/model/item.data");
    let mut old = OldScript::default();
    let mut command = Command::default();
    let mut about = String::new();
    let mut text = String::new();
    let mut open = Vec::new();
    loop {
        match reader.next_token()? {
            Token::Start(tag) => {
                let (name, byte_count) = (tag.local_name().to_vec(), tag.byte_count());
                open.push((name, usize_from_u64(reader.offset()) - byte_count));
                text.clear();
            }
            Token::Text(piece) => text.push_str(&piece.decode()),
            Token::End => {
                let end = usize_from_u64(reader.offset());
                let Some((name, start)) = open.pop() else {
                    continue;
                };
                match name.as_slice() {
                    b"Text" => {
                        command.text_place = start..end;
                        command.statements = read_statements(&text);
                        command.script = std::mem::take(&mut text);
                    }
                    b"Command" => old.commands.push(Command {
                        place: start..end,
                        ..std::mem::take(&mut command)
                    }),
                    b"Commands" => old.commands_end = xml[..end].rfind("</"),
                    b"CalculationReference" => about = text.trim().to_owned(),
                    b"CalculationProperty" => {
                        old.properties
                            .push((start..end, std::mem::take(&mut about)));
                    }
                    b"CalculationProperties" => old.property_list = Some(start..end),
                    _ => {}
                }
                text.clear();
            }
            Token::Finish => return Ok(old),
        }
    }
}

fn read_statements(script: &str) -> Vec<(Range<usize>, Statement)> {
    let places = statements(script);
    places
        .map(|place| (place.clone(), read_statement(&script[place])))
        .collect()
}

fn read_statement(statement: &str) -> Statement {
    if let Some(definition) = statement.strip_prefix(CREATE_MEASURE) {
        return match read_measure(definition.trim_start()) {
            Some(Defined::ByPerson(measure)) => Statement::Measure(measure),
            Some(Defined::ByPivot(name)) => Statement::PivotMeasure(name),
            None => Statement::Other,
        };
    }

    let of_kpi = statement.strip_prefix(CREATE_KPI);
    let name = of_kpi.and_then(|rest| enclosed(&rest[rest.find('[')?..], ']'));
    match name {
        Some((measure, _)) => Statement::Kpi {
            measure,
            helpers: helpers_of_kpi(statement),
        },
        None => Statement::Other,
    }
}

#[cfg(test)]
mod tests;
