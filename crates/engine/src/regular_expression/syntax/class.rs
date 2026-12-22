const ASCII_END: char = '\x7f';

/// The first and last character of each range.
pub(super) type Ranges = Vec<(char, char)>;

/// A set of characters.
#[derive(Debug)]
pub(in crate::regular_expression) struct Class {
    /// Sorted, with a gap between any two.
    ranges: Ranges,
    /// One bit for each ASCII character in it.
    ascii: u128,
}

impl Class {
    pub(super) fn new(ranges: Ranges) -> Self {
        let mut class = Self { ranges, ascii: 0 };
        class.settle();
        class
    }

    /// Sorts and joins the ranges and works out the bits.
    fn settle(&mut self) {
        self.ranges.sort_unstable();
        self.ranges.dedup_by(|later, earlier| {
            let is_joined = later.0 <= earlier.1 || Some(later.0) == after(earlier.1);
            if is_joined {
                earlier.1 = earlier.1.max(later.1);
            }

            is_joined
        });

        self.ascii = self
            .ranges
            .iter()
            .filter(|(start, _)| start.is_ascii())
            .flat_map(|&(start, end)| start..=end.min(ASCII_END))
            .fold(0, |bits, character| bits | 1 << u32::from(character));
    }

    pub(super) fn into_ranges(self) -> Ranges {
        self.ranges
    }

    /// Adds the other case of the letters A to Z.
    pub(super) fn ignore_case(&mut self) {
        let letters = |&(start, end): &(char, char)| {
            [('a', 'z'), ('A', 'Z')].map(|(first, last)| (start.max(first), end.min(last)))
        };
        let others: Ranges = self
            .ranges
            .iter()
            .flat_map(letters)
            .filter(|(low, high)| low <= high)
            .map(|(low, high)| (other_case(low), other_case(high)))
            .collect();

        self.ranges.extend(others);
        self.settle();
    }

    pub(super) fn negate(&mut self) {
        let mut gaps = Vec::with_capacity(self.ranges.len() + 1);
        let mut start = Some('\0');
        for &(first, last) in &self.ranges {
            let gap = start.zip(before(first));
            gaps.extend(gap.filter(|(low, high)| low <= high));
            start = after(last);
        }

        gaps.extend(start.map(|low| (low, char::MAX)));
        self.ranges = gaps;
        self.settle();
    }

    pub(in crate::regular_expression) fn contains(&self, character: char) -> bool {
        if character.is_ascii() {
            return self.ascii & 1 << u32::from(character) != 0;
        }

        let later = self
            .ranges
            .partition_point(|&(start, _)| start <= character);
        later
            .checked_sub(1)
            .is_some_and(|index| character <= self.ranges[index].1)
    }
}

const fn other_case(letter: char) -> char {
    if letter.is_ascii_lowercase() {
        letter.to_ascii_uppercase()
    } else {
        letter.to_ascii_lowercase()
    }
}

fn after(character: char) -> Option<char> {
    (character..=char::MAX).nth(1)
}

fn before(character: char) -> Option<char> {
    ('\0'..character).next_back()
}

/// `\d`, `\s` and `\w` take ASCII characters only.
pub(super) fn perl_ranges(letter: char) -> Ranges {
    match letter {
        'd' => vec![('0', '9')],
        's' => vec![('\t', '\r'), (' ', ' ')],
        _ => vec![('0', '9'), ('A', 'Z'), ('_', '_'), ('a', 'z')],
    }
}

pub(super) fn named_ranges(name: &str) -> Option<Ranges> {
    let ranges: &[(char, char)] = match name {
        "alnum" => &[('0', '9'), ('A', 'Z'), ('a', 'z')],
        "alpha" => &[('A', 'Z'), ('a', 'z')],
        "ascii" => &[('\0', '\x7f')],
        "blank" => &[('\t', '\t'), (' ', ' ')],
        "cntrl" => &[('\0', '\x1f'), ('\x7f', '\x7f')],
        "digit" => &[('0', '9')],
        "graph" => &[('!', '~')],
        "lower" => &[('a', 'z')],
        "print" => &[(' ', '~')],
        "punct" => &[('!', '/'), (':', '@'), ('[', '`'), ('{', '~')],
        "space" => return Some(perl_ranges('s')),
        "upper" => &[('A', 'Z')],
        "word" => return Some(perl_ranges('w')),
        "xdigit" => &[('0', '9'), ('A', 'F'), ('a', 'f')],
        _ => return None,
    };

    Some(ranges.to_vec())
}
