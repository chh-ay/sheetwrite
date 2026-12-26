//! Which section of a format code shows a number.

use sheetwrite_base::format_code::code_bytes;
use sheetwrite_base::format_code::sections;
use sheetwrite_base::format_code::starts_with_general;
use sheetwrite_base::format_code::MAX_SECTIONS;

use super::has_text_placeholder;

/// How a code shows one number.
pub(super) enum Choice<'a> {
    /// A section and the value it shows.
    Section(&'a str, f64),
    /// As General would: the Text format, `@` alone, a number that misses the
    /// condition of the only section, and a section of a condition alone.
    General,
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

    let is_condition_alone = |part: &str| {
        part.find(']') == part.len().checked_sub(1) && section_condition(part).is_some()
    };
    if matches!(conditional, Some(Choice::Section(part, _)) if is_condition_alone(part)) {
        return Choice::General;
    }

    conditional.unwrap_or_else(|| match (parts.len(), number) {
        (1, _) => Choice::Section(parts[0], number),
        (_, value) if value < 0.0 => Choice::Section(parts[1], number.abs()),
        (2.., value) if value == 0.0 && parts.len() >= 3 => Choice::Section(parts[2], number),
        _ => Choice::Section(parts[0], number),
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

    let is_only_general = second_part.is_none() && shows_general(first_part);

    match first {
        Some(condition) if condition.meets(number) => {
            // `[<0]General` keeps the sign, unlike `[<0]0`.
            let value = if is_only_general {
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
        // A code of digits falls back to General, and a code of General itself does not.
        return Some(if skips_text || is_only_general {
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
    code_bytes(part.as_bytes()).any(|(at, _)| part.get(at..).is_some_and(starts_with_general))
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
    let mut rest = section;
    loop {
        let (open, _) = code_bytes(rest.as_bytes()).find(|&(_, byte)| byte == b'[')?;
        let inside = &rest[open + 1..];
        let close = inside.find(']')?;
        if let Some(condition) = Condition::parse(&inside[..close]) {
            return Some(condition);
        }
        rest = &inside[close + 1..];
    }
}
