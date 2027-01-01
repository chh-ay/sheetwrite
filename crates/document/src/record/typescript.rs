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
}

impl TypeScript {
    /// Returns the name. `fields` gives the types of the fields, whose own declarations follow.
    pub(crate) fn interface(
        &mut self,
        name: &'static str,
        fields: impl FnOnce(&mut Self) -> Vec<Field>,
    ) -> String {
        self.declare(name, |types| {
            let lines = fields(types).into_iter().map(|field| {
                let mark = if field.can_be_left_out { "?" } else { "" };
                format!("  readonly {}{mark}: {};\n", field.name, field.type_text)
            });
            format!(
                "export interface {name} {{\n{}}}\n",
                lines.collect::<String>()
            )
        })
    }

    pub(crate) fn union_of_words(&mut self, name: &'static str, words: &[&str]) -> String {
        self.declare(name, |_| {
            let quoted: Vec<_> = words.iter().map(|word| format!("\"{word}\"")).collect();
            let line = format!("export type {name} = {};\n", quoted.join(" | "));
            if line.trim_end().len() <= LINE_WIDTH {
                line
            } else {
                format!("export type {name} =\n  | {};\n", quoted.join("\n  | "))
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
