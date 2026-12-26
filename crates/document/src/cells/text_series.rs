//! Texts that Excel counts on when it fills cells and when it names a new column.
//! Recorded in Excel 16.0 (build 20625).

/// More digits aren't counted: Excel's numbers have 15.
const DIGIT_COUNT_MAX: usize = 15;
const QUARTER_WORDS: [&str; 3] = ["q", "qtr", "quarter"];

/// Each starts again after its last word.
pub const WORD_LISTS: [&[&str]; 4] = [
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

/// Where a text has its number, with what stands around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place<'t> {
    /// `Qtr 3`. After 4 comes 1.
    Quarter { label: &'t str },
    /// `3rd Qtr`, which starts again in the same way.
    OrdinalQuarter { is_upper: bool, rest: &'t str },
    /// `1st` or `1st place`.
    Ordinal { is_upper: bool, rest: &'t str },
    /// `9 lives`
    Start { rest: &'t str },
    /// `Item 1`
    End { start: &'t str },
}

/// A text that holds a number to count on.
#[derive(Clone, Copy, Debug)]
pub struct CountedText<'t> {
    place: Place<'t>,
    pub number: i64,
    /// `09` is followed by `10`, and `009` by `010`.
    digit_count_min: usize,
}

impl<'t> CountedText<'t> {
    #[must_use]
    pub fn new(text: &'t str) -> Option<Self> {
        Self::at_start(text).or_else(|| Self::at_end(text))
    }

    fn at_start(text: &'t str) -> Option<Self> {
        let after_digits = text.trim_start_matches(|character: char| character.is_ascii_digit());
        let digits = text.strip_suffix(after_digits)?;
        let number = number_of(digits)?;
        let counted = |place| {
            Some(Self {
                place,
                number,
                digit_count_min: 0,
            })
        };
        if after_digits.starts_with(' ') && !after_digits.trim().is_empty() {
            return counted(Place::Start { rest: after_digits });
        }

        let (ending, rest) = after_digits.split_at_checked(2)?;
        let is_upper = ending == ending.to_ascii_uppercase();
        if ending != ordinal_ending(number, is_upper) {
            return None;
        }
        if (1..=4).contains(&number) && is_quarter_word(rest.trim_start()) {
            return counted(Place::OrdinalQuarter { is_upper, rest });
        }
        let is_word_longer = rest.starts_with(|next: char| next.is_ascii_alphabetic());
        (!is_word_longer).then(|| counted(Place::Ordinal { is_upper, rest }))?
    }

    fn at_end(text: &'t str) -> Option<Self> {
        let start = text.trim_end_matches(|character: char| character.is_ascii_digit());
        let digits = text.strip_prefix(start)?;
        let number = number_of(digits)?;
        let is_quarter =
            digits.len() == 1 && (1..=4).contains(&number) && is_quarter_word(start.trim_end());

        Some(Self {
            place: if is_quarter {
                Place::Quarter { label: start }
            } else {
                Place::End { start }
            },
            number,
            digit_count_min: if digits.starts_with('0') {
                digits.len()
            } else {
                0
            },
        })
    }

    /// Whether both belong to one series, whatever their numbers.
    #[must_use]
    pub fn is_like(&self, other: &Self) -> bool {
        self.place == other.place
    }

    /// The text with another number. Below 0, Excel leaves out the sign.
    #[must_use]
    pub fn with_number(&self, number: i64) -> String {
        let count = number.saturating_abs();
        let quarter = (number - 1).rem_euclid(4) + 1;
        let ordinal =
            |shown, is_upper, rest| format!("{shown}{}{rest}", ordinal_ending(shown, is_upper));

        match self.place {
            Place::Quarter { label } => format!("{label}{quarter}"),
            Place::OrdinalQuarter { is_upper, rest } => ordinal(quarter, is_upper, rest),
            Place::Ordinal { is_upper, rest } => ordinal(count, is_upper, rest),
            Place::Start { rest } => format!("{count}{rest}"),
            Place::End { start } => {
                format!("{start}{count:0width$}", width = self.digit_count_min)
            }
        }
    }
}

/// The word in the letters of the sample: `tue` after `mon`, and `TUE` after `MON`.
#[must_use]
pub fn in_letters_of(word: &str, sample: &str) -> String {
    let mut letters = sample.chars();
    let is_lower = |letter: Option<char>| letter.is_some_and(char::is_lowercase);
    let is_upper = |letter: Option<char>| letter.is_some_and(char::is_uppercase);
    if is_lower(letters.next()) {
        word.to_lowercase()
    } else if is_upper(letters.next()) {
        word.to_uppercase()
    } else {
        word.to_owned()
    }
}

/// `None` when the text doesn't start a series.
pub(crate) fn next_in_series(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let next_word = WORD_LISTS.iter().find_map(|list| {
        let position = list
            .iter()
            .position(|word| word.eq_ignore_ascii_case(trimmed))?;
        list.get(position + 1).or_else(|| list.first())
    });

    next_word.map_or_else(
        || CountedText::new(trimmed).map(|counted| counted.with_number(counted.number + 1)),
        |word| Some(in_letters_of(word, trimmed)),
    )
}

fn is_quarter_word(text: &str) -> bool {
    QUARTER_WORDS
        .iter()
        .any(|word| word.eq_ignore_ascii_case(text))
}

fn number_of(digits: &str) -> Option<i64> {
    (digits.len() <= DIGIT_COUNT_MAX)
        .then(|| digits.parse().ok())
        .flatten()
}

const fn ordinal_ending(number: i64, is_upper: bool) -> &'static str {
    let is_teen = matches!(number.rem_euclid(100), 11..=13);
    match (number.rem_euclid(10), is_upper) {
        (1, false) if !is_teen => "st",
        (1, true) if !is_teen => "ST",
        (2, false) if !is_teen => "nd",
        (2, true) if !is_teen => "ND",
        (3, false) if !is_teen => "rd",
        (3, true) if !is_teen => "RD",
        (_, false) => "th",
        (_, true) => "TH",
    }
}
