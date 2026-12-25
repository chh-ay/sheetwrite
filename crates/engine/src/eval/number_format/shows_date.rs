use sheetwrite_document::NumberFormat;

pub(crate) fn shows_date(format: &NumberFormat) -> bool {
    match format {
        // 14 to 17 and 22 are dates everywhere, the others in East Asian versions of Excel. The
        // numbers between them are times.
        NumberFormat::BuiltIn(number) => {
            matches!(number.get(), 14..=17 | 22 | 27..=31 | 36 | 50..=54 | 57 | 58)
        }
        NumberFormat::Code(code) => code_shows_date(code.as_str()),
    }
}

/// Whether a format code has a day, month or year. `m` means minutes beside hours or seconds.
fn code_shows_date(code: &str) -> bool {
    let mut letters = code.chars();
    let (mut has_month, mut has_time) = (false, false);

    while let Some(letter) = letters.next() {
        match letter.to_ascii_lowercase() {
            'y' | 'd' => return true,
            'm' => has_month = true,
            'h' | 's' => has_time = true,
            // The next character is shown, or as wide as a gap.
            '\\' | '_' | '*' => _ = letters.next(),
            '"' => _ = letters.by_ref().find(|end| *end == '"'),
            // A color, a currency, a condition, or elapsed time such as `[h]`.
            '[' => has_time |= elapsed_time(letters.by_ref()),
            _ => {}
        }
    }

    has_month && !has_time
}

/// Takes a bracket up to its end. Only elapsed time has one of `h`, `m` or `s` and nothing else.
fn elapsed_time(letters: &mut impl Iterator<Item = char>) -> bool {
    let inside: String = letters.take_while(|end| *end != ']').collect();
    let lower = inside.to_ascii_lowercase();
    !lower.is_empty()
        && lower
            .chars()
            .all(|letter| matches!(letter, 'h' | 'm' | 's'))
}

#[cfg(test)]
mod tests;
