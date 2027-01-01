//! The TypeScript types of records, from the names that their macros know.

use super::Record;

const LINE_WIDTH: usize = 100;

/// Declarations in the order in which they were asked for.
#[derive(Default)]
pub struct TypeScript(Vec<(&'static str, String)>);

pub(crate) struct Field {
    pub(crate) name: &'static str,
    pub(crate) can_be_left_out: bool,
    pub(crate) type_text: String,
}

impl Field {
    pub(crate) fn of<T: Record>(name: &'static str, types: &mut TypeScript) -> Self {
        Self {
            name,
            can_be_left_out: T::CAN_BE_LEFT_OUT,
            type_text: T::typescript(types),
        }
    }

    fn line(&self) -> String {
        let mark = if self.can_be_left_out { "?" } else { "" };
        format!("  readonly {}{mark}: {};\n", self.name, self.type_text)
    }
}

impl TypeScript {
    /// Returns the name. `fields` gives the types of the fields, whose own declarations follow.
    pub(crate) fn interface(
        &mut self,
        name: &'static str,
        fields: impl FnOnce(&mut Self) -> Vec<Field>,
    ) -> String {
        self.declare(name, |types| {
            let lines: String = fields(types).iter().map(Field::line).collect();
            format!("export interface {name} {{\n{lines}}}\n")
        })
    }

    pub(crate) fn union_of_words(&mut self, name: &'static str, words: &[&str]) -> String {
        self.union(name, |_| {
            words.iter().map(|word| format!("\"{word}\"")).collect()
        })
    }

    pub(crate) fn union(
        &mut self,
        name: &'static str,
        members: impl FnOnce(&mut Self) -> Vec<String>,
    ) -> String {
        self.declare(name, |types| {
            let texts = members(types);
            let line = format!("export type {name} = {};\n", texts.join(" | "));
            if line.trim_end().len() <= LINE_WIDTH {
                line
            } else {
                format!("export type {name} =\n  | {};\n", texts.join("\n  | "))
            }
        })
    }

    pub(crate) fn into_text(self) -> String {
        let declarations: Vec<_> = self.0.into_iter().map(|(_, text)| text).collect();
        declarations.join("\n")
    }

    fn declare(&mut self, name: &'static str, text: impl FnOnce(&mut Self) -> String) -> String {
        if self.0.iter().all(|(known, _)| *known != name) {
            let place = self.0.len();
            self.0.push((name, String::new()));
            self.0[place].1 = text(self);
        }
        name.to_owned()
    }
}
