//! Which section of a format code shows a number.

use sheetwrite_base::format_code::{
    brackets, sections, starts_with_general, Piece, Pieces, MAX_SECTIONS,
};

use super::{color_number, has_text_placeholder};

/// How a code shows one number.
pub(super) enum Choice<'a> {
    /// A section and the value it shows.
    Section(&'a str, f64),
    /// As General would: the Text format, `@` alone, and a number that misses the
    /// condition of the only section.
    General,
    /// As General would, in the color of this section, which is only a condition and colors.
    /// Excel 16.0.20625 shows 7 with `[>5][Red]` as 7, and with `-[>5]` as `-`.
    GeneralIn(&'a str, f64),
    /// `#VALUE!`: no section takes the number.
    Nothing,
}

pub(super) fn section_for(number: f64, code: &str) -> Choice<'_> {
    let (all_parts, count) = sections(code);
    // A last section that holds `@` is the text section, which numbers skip.
    // `contains` is a fast byte search; most codes have no `@`.
    let skips_text =
        count < MAX_SECTIONS && code.contains('@') && has_text_placeholder(all_parts[count - 1]);
    if skips_text && count == 1 {
        return if section_condition(all_parts[0]).is_some() {
            Choice::Nothing
        } else {
            Choice::General
        };
    }
    let parts = &all_parts[..count - usize::from(skips_text)];
    // `contains` is a fast byte search; most codes have no brackets.
    let conditional = if code.contains('[') {
        conditional_section(parts, number, skips_text)
    } else {
        None
    };

    match conditional {
        Some(Choice::Section(part, value)) if is_condition_alone(part) => {
            Choice::GeneralIn(part, value)
        }
        Some(choice) => choice,
        None => match (parts.len(), number) {
            (1, _) => Choice::Section(parts[0], number),
            (_, value) if value < 0.0 => Choice::Section(parts[1], number.abs()),
            (2.., value) if value == 0.0 && parts.len() >= 3 => Choice::Section(parts[2], number),
            _ => Choice::Section(parts[0], number),
        },
    }
}

/// Whether the section has nothing but its condition and colors. A language, as in `[$-409][>5]`,
/// is more: Excel shows an empty text then.
fn is_condition_alone(part: &str) -> bool {
    section_condition(part).is_some()
        && Pieces::of(part.as_bytes()).all(|(_, piece)| {
            let Piece::Bracket(range) = piece else {
                return false;
            };
            let inside = &part[range];
            Condition::parse(inside).is_some() || color_number(inside).is_some()
        })
}

/// What a code with a condition, such as `[>=100]`, chooses for `number`;
/// `None` when no section has a condition. Of the first two sections, the
/// first whose condition `number` meets wins; a first section without one
/// takes the numbers above zero. Otherwise a second section without a
/// condition takes the negative numbers, and all others when it is the last.
/// The third takes the rest. A section that only negative numbers meet shows
/// the magnitude, as the negative section does, and so does a second one after
/// a condition that parts the numbers at zero or below; the others keep the sign.
fn conditional_section<'a>(parts: &[&'a str], number: f64, skips_text: bool) -> Option<Choice<'a>> {
    if !parts.iter().any(|part| section_condition(part).is_some()) {
        return None;
    }
    let first_part = *parts.first()?;
    let second_part = parts.get(1).copied();
    let first = section_condition(first_part);
    let second = second_part.and_then(section_condition);

    // Excel saves `[<5]0` as `[<5]0;General`, so such a code has a second section. A section that
    // shows General gets none, and by the numbers shown, neither does one before a text section.
    let is_only_section = second_part.is_none()
        && (skips_text || shows_general(first_part) || is_condition_alone(first_part));

    match first {
        Some(condition) if condition.meets(number) => {
            // `[<0]General`, `[<0]` and `[<0]0;@` keep the sign, unlike `[<0]0` and `[<0];0`.
            let value = if is_only_section {
                number
            } else {
                condition.shown(number)
            };
            return Some(Choice::Section(first_part, value));
        }
        None if second.is_some() && number > 0.0 => {
            return Some(Choice::Section(first_part, number));
        }
        _ => {}
    }

    if let (Some(part), Some(condition)) = (second_part, second) {
        if condition.meets(number) {
            return Some(Choice::Section(part, condition.shown(number)));
        }
    }

    let third_part = parts.get(2).copied();
    if second.is_some() {
        return Some(third_part.map_or(Choice::Nothing, |part| Choice::Section(part, number)));
    }

    let Some(part) = second_part else {
        return Some(if is_only_section {
            Choice::Nothing
        } else {
            Choice::General
        });
    };
    let shows_magnitude =
        third_part.is_some() || first.is_some_and(Condition::parts_at_zero_or_below);

    Some(match third_part {
        Some(rest) if number >= 0.0 => Choice::Section(rest, number),
        _ if shows_magnitude => Choice::Section(part, number.abs()),
        _ => Choice::Section(part, number),
    })
}

fn shows_general(part: &str) -> bool {
    Pieces::of(part.as_bytes()).any(|(start, piece)| {
        matches!(piece, Piece::Character(b'G' | b'g')) && starts_with_general(&part[start..])
    })
}

/// A comparison in a section's brackets, such as `[<=100]`.
#[derive(Clone, Copy)]
struct Condition {
    operator: Comparison,
    operand: f64,
}

#[derive(Clone, Copy)]
enum Comparison {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

impl Condition {
    /// Reads the text inside the brackets: an operator, optional spaces and
    /// a decimal number, such as `>=100` or `<-2.5`.
    fn parse(content: &str) -> Option<Self> {
        const OPERATORS: [(&str, Comparison); 6] = [
            ("<=", Comparison::LessOrEqual),
            (">=", Comparison::GreaterOrEqual),
            ("<>", Comparison::NotEqual),
            ("<", Comparison::Less),
            (">", Comparison::Greater),
            ("=", Comparison::Equal),
        ];
        let (operator, rest) = OPERATORS.iter().find_map(|&(text, operator)| {
            content.strip_prefix(text).map(|rest| (operator, rest))
        })?;
        let number = rest.trim_start();
        let is_decimal = !number.starts_with('+')
            && number.bytes().all(|byte| {
                byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'+' | b'e' | b'E')
            });
        let operand = number.parse().ok().filter(|_| is_decimal)?;
        Some(Self { operator, operand })
    }

    fn meets(self, value: f64) -> bool {
        match self.operator {
            Comparison::Less => value < self.operand,
            Comparison::LessOrEqual => value <= self.operand,
            Comparison::Greater => value > self.operand,
            Comparison::GreaterOrEqual => value >= self.operand,
            Comparison::Equal => value == self.operand,
            Comparison::NotEqual => value != self.operand,
        }
    }

    fn parts_at_zero_or_below(self) -> bool {
        self.operand <= 0.0 && !matches!(self.operator, Comparison::Equal | Comparison::NotEqual)
    }

    /// The value the section shows for `number`, which meets the condition.
    fn shown(self, number: f64) -> f64 {
        let is_only_negative = match self.operator {
            Comparison::Less => self.operand <= 0.0,
            Comparison::LessOrEqual | Comparison::Equal => self.operand < 0.0,
            Comparison::Greater | Comparison::GreaterOrEqual | Comparison::NotEqual => false,
        };

        if is_only_negative {
            -number
        } else {
            number
        }
    }
}

/// The first condition among the brackets of `section`; colors and other
/// brackets are skipped.
fn section_condition(section: &str) -> Option<Condition> {
    brackets(section).find_map(Condition::parse)
}
