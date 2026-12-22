//! The text that comes after another one when Excel fills a series, which is how
//! it names a new column. Recorded in Excel 16.0 (build 20625).

const LISTS: [&[&str]; 4] = [
    &[
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    &[
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    &[
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
];

/// More digits aren't counted on: Excel's numbers have 15.
const DIGIT_COUNT_MAX: usize = 15;

/// `None` when the text doesn't start a series.
pub(super) fn next_in_series(text: &str) -> Option<String> {
    let trimmed = text.trim();

    next_in_list(trimmed)
        .or_else(|| next_quarter(trimmed))
        .or_else(|| next_number_at_end(trimmed))
        .or_else(|| next_number_at_start(trimmed))
}

fn next_in_list(text: &str) -> Option<String> {
    let (list, position) = LISTS.iter().find_map(|list| {
        let position = list.iter().position(|word| *word == text)?;
        Some((list, position))
    })?;

    let next = list.get(position + 1).or_else(|| list.first())?;
    Some((*next).to_owned())
}

/// `Q4` is followed by `Q1`.
fn next_quarter(text: &str) -> Option<String> {
    let start = text.strip_suffix('4')?;
    let word = start.trim_end();
    let is_quarter = ["q", "qtr", "quarter"].contains(&word.to_ascii_lowercase().as_str());

    is_quarter.then(|| format!("{start}1"))
}

fn next_number_at_end(text: &str) -> Option<String> {
    let start = text.trim_end_matches(|character: char| character.is_ascii_digit());
    let digits = text.strip_prefix(start)?;

    Some(format!("{start}{}", counted_on(digits)?))
}

/// `9 lives` or `1st`.
fn next_number_at_start(text: &str) -> Option<String> {
    let rest = text.trim_start_matches(|character: char| character.is_ascii_digit());
    let digits = text.strip_suffix(rest)?;
    let next = counted_on(digits)?;

    if rest.starts_with(' ') {
        return Some(format!("{next}{rest}"));
    }

    let is_ordinal = rest == ordinal_ending(digits);
    is_ordinal.then(|| format!("{next}{}", ordinal_ending(&next)))
}

fn ordinal_ending(digits: &str) -> &'static str {
    let is_teen = digits.len() >= 2 && digits[..digits.len() - 1].ends_with('1');

    match digits.bytes().last() {
        Some(b'1') if !is_teen => "st",
        Some(b'2') if !is_teen => "nd",
        Some(b'3') if !is_teen => "rd",
        _ => "th",
    }
}

/// `09` is followed by `10`, and `009` by `010`.
fn counted_on(digits: &str) -> Option<String> {
    if digits.is_empty() || digits.len() > DIGIT_COUNT_MAX {
        return None;
    }

    let next = digits.parse::<u64>().ok()? + 1;
    Some(format!("{next:0width$}", width = digits.len()))
}
