use super::look::Look;
use super::PatternRefused;

mod class;
mod node;

use class::Ranges;

pub(super) use class::Class;
pub(super) use node::Node;
pub(super) use node::NodeKind;

/// Excel refuses `a{65536}`.
const REPEATS_MAX: u32 = 65_535;
const NESTING_MAX: usize = 50;

type Parsed<T> = Result<T, PatternRefused>;

pub(super) struct Syntax {
    pub(super) root: Node,
    pub(super) classes: Vec<Class>,
    pub(super) group_count: usize,
}

pub(super) fn read(pattern: &str, ignores_case: bool) -> Parsed<Syntax> {
    let mut parser = Parser {
        pattern,
        position: 0,
        flags: Flags {
            ignores_case,
            ..Flags::default()
        },
        classes: Vec::new(),
        group_count: 0,
        group_names: Vec::new(),
    };
    let root = parser.choice(0)?;

    Ok(Syntax {
        root,
        classes: parser.classes,
        group_count: parser.group_count,
    })
}

#[derive(Clone, Copy, Default)]
struct Flags {
    ignores_case: bool,
    has_lines: bool,
    dot_takes_newline: bool,
    is_lazy: bool,
    any_line_end: bool,
    ignores_space: bool,
}

/// What a backslash and the characters after it stand for.
enum Escape {
    Char(char),
    Class(Ranges),
    Look(Look),
}

/// How often a part is repeated. `most` is `None` for any number.
struct Repeats {
    least: u32,
    most: Option<u32>,
}

struct Parser<'p> {
    pattern: &'p str,
    position: usize,
    flags: Flags,
    classes: Vec<Class>,
    group_count: usize,
    group_names: Vec<&'p str>,
}

impl<'p> Parser<'p> {
    fn rest(&self) -> &'p str {
        &self.pattern[self.position..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Moves past one character and gives the one after it.
    fn advance(&mut self) -> Option<char> {
        self.position += self.peek().map_or(0, char::len_utf8);
        self.peek()
    }

    /// [`Self::advance`], and past the space that the flag `x` ignores.
    fn advance_past_space(&mut self) -> Option<char> {
        self.advance();
        self.skip_space();
        self.peek()
    }

    fn take(&mut self) -> Parsed<char> {
        let taken = self.peek().ok_or(PatternRefused)?;
        self.advance();
        Ok(taken)
    }

    fn take_prefix(&mut self, prefix: &str) -> bool {
        let is_next = self.rest().starts_with(prefix);
        if is_next {
            self.position += prefix.len();
        }

        is_next
    }

    fn skip_space(&mut self) {
        if self.flags.ignores_space {
            self.position = self.pattern.len() - without_space(self.rest()).len();
        }
    }

    /// The character after the next one, and after any ignored space.
    fn peek_second(&self) -> Option<char> {
        let mut rest = self.rest().chars();
        rest.next();

        let after = rest.as_str();
        let seen = if self.flags.ignores_space {
            without_space(after)
        } else {
            after
        };
        seen.chars().next()
    }

    fn choice(&mut self, depth: usize) -> Parsed<Node> {
        if depth > NESTING_MAX {
            return Err(PatternRefused);
        }

        let mut choices = Vec::new();
        let mut sequence = Vec::new();
        loop {
            self.skip_space();
            match self.peek() {
                Some(')') if depth == 0 => return Err(PatternRefused),
                None | Some(')') => break,
                Some('(') => sequence.extend(self.parentheses(depth)?),
                Some('|') => {
                    self.advance();
                    choices.push(Node::sequence(std::mem::take(&mut sequence))?);
                }
                Some('[') => sequence.push(self.class()?),
                Some(sign @ ('?' | '*' | '+' | '{')) => {
                    let repeated = sequence.pop().ok_or(PatternRefused)?;
                    sequence.push(self.repeat(repeated, sign)?);
                }
                Some(_) => sequence.push(self.single()?),
            }
        }

        choices.push(Node::sequence(sequence)?);
        Node::choice(choices)
    }

    /// `None` for flags alone, such as `(?i)`, which apply to what follows.
    fn parentheses(&mut self, depth: usize) -> Parsed<Option<Node>> {
        let enclosing = self.flags;
        let group = self.group(depth)?;
        if group.is_some() {
            self.flags = enclosing;
        }

        if self.take()? == ')' {
            Ok(group)
        } else {
            Err(PatternRefused)
        }
    }

    /// What is inside the parentheses.
    fn group(&mut self, depth: usize) -> Parsed<Option<Node>> {
        self.advance_past_space();
        if ["?=", "?!", "?<=", "?<!"]
            .iter()
            .any(|look_around| self.rest().starts_with(look_around))
        {
            return Err(PatternRefused);
        }

        let is_named = self.take_prefix("?P<") || self.take_prefix("?<");
        if !is_named && self.take_prefix("?") {
            let start = self.position;
            self.flags = self.new_flags()?;
            let is_flags_alone = self.peek() == Some(')');
            if is_flags_alone && self.position == start {
                return Err(PatternRefused);
            }

            if is_flags_alone {
                return Ok(None);
            }

            self.advance();
            return self.choice(depth + 1).map(Some);
        }

        self.group_count += 1;
        let index = self.group_count;
        if is_named {
            self.group_name()?;
        }

        let inner = self.choice(depth + 1)?;
        Node::group(index, inner).map(Some)
    }

    fn group_name(&mut self) -> Parsed<()> {
        let (name, _) = self.rest().split_once('>').ok_or(PatternRefused)?;
        let is_valid = name.chars().enumerate().all(|(index, character)| {
            character == '_'
                || character.is_alphabetic()
                || index > 0
                    && (character.is_alphanumeric() || matches!(character, '.' | '[' | ']'))
        });
        if name.is_empty() || !is_valid {
            return Err(PatternRefused);
        }

        let Err(place) = self.group_names.binary_search(&name) else {
            return Err(PatternRefused);
        };
        self.group_names.insert(place, name);
        self.position += name.len() + 1;
        Ok(())
    }

    /// The flags up to `:` or `)`, such as `i-s`.
    fn new_flags(&mut self) -> Parsed<Flags> {
        let mut flags = self.flags;
        let mut is_set = true;
        let mut seen = String::new();
        loop {
            let letter = self.peek().ok_or(PatternRefused)?;
            if matches!(letter, ':' | ')') {
                break;
            }

            if seen.contains(letter) {
                return Err(PatternRefused);
            }

            seen.push(letter);
            match letter {
                '-' => is_set = false,
                'i' => flags.ignores_case = is_set,
                'm' => flags.has_lines = is_set,
                's' => flags.dot_takes_newline = is_set,
                'U' => flags.is_lazy = is_set,
                'R' => flags.any_line_end = is_set,
                'x' => flags.ignores_space = is_set,
                'u' => {}
                _ => return Err(PatternRefused),
            }

            self.advance();
        }

        if seen.ends_with('-') {
            return Err(PatternRefused);
        }

        Ok(flags)
    }

    fn repeat(&mut self, repeated: Node, sign: char) -> Parsed<Node> {
        let Repeats { least, most } = match sign {
            '?' => Repeats {
                least: 0,
                most: Some(1),
            },
            '*' => Repeats {
                least: 0,
                most: None,
            },
            '+' => Repeats {
                least: 1,
                most: None,
            },
            _ => self.repeats()?,
        };
        let after = if sign == '{' {
            self.advance_past_space()
        } else {
            self.advance()
        };
        let is_marked = after == Some('?');
        if is_marked {
            self.advance();
        }

        if least > REPEATS_MAX || most.is_some_and(|limit| limit < least || limit > REPEATS_MAX) {
            return Err(PatternRefused);
        }

        let is_greedy = is_marked == self.flags.is_lazy;
        Node::repeat(repeated, least, most, is_greedy)
    }

    /// Reads `{2}`, `{2,}` or `{2,5}` up to the brace.
    fn repeats(&mut self) -> Parsed<Repeats> {
        self.advance_past_space();
        let least = self.decimal()?;
        let most = if self.peek() != Some(',') {
            Some(least)
        } else if self.advance_past_space() == Some('}') {
            None
        } else {
            Some(self.decimal()?)
        };

        if self.peek() == Some('}') {
            Ok(Repeats { least, most })
        } else {
            Err(PatternRefused)
        }
    }

    /// Unlike elsewhere, space around the number is ignored without the flag.
    fn decimal(&mut self) -> Parsed<u32> {
        while self.peek().is_some_and(char::is_whitespace) {
            self.advance();
        }

        let mut number = None;
        while let Some(digit) = self.peek().and_then(|character| character.to_digit(10)) {
            let next = number.unwrap_or(0_u32).checked_mul(10);
            number = next.and_then(|tens| tens.checked_add(digit));
            if number.is_none() {
                return Err(PatternRefused);
            }

            self.advance_past_space();
        }

        while self.peek().is_some_and(char::is_whitespace) {
            self.advance_past_space();
        }

        number.ok_or(PatternRefused)
    }

    fn single(&mut self) -> Parsed<Node> {
        let node = match self.take()? {
            '\\' => match self.escape()? {
                Escape::Char(character) => self.character(character),
                Escape::Class(ranges) => self.class_node(Class::new(ranges)),
                Escape::Look(look) => Node::look(look),
            },
            '.' => {
                let ranges = self.dot();
                self.class_node(Class::new(ranges))
            }
            '^' => Node::look(match self.flags {
                Flags {
                    has_lines: false, ..
                } => Look::TextStart,
                Flags {
                    any_line_end: false,
                    ..
                } => Look::LineStart,
                _ => Look::AnyLineStart,
            }),
            '$' => Node::look(match self.flags {
                Flags {
                    has_lines: false, ..
                } => Look::TextEnd,
                Flags {
                    any_line_end: false,
                    ..
                } => Look::LineEnd,
                _ => Look::AnyLineEnd,
            }),
            character => self.character(character),
        };

        Ok(node)
    }

    fn dot(&self) -> Ranges {
        if self.flags.dot_takes_newline {
            vec![('\0', char::MAX)]
        } else if self.flags.any_line_end {
            vec![('\0', '\t'), ('\x0b', '\x0c'), ('\x0e', char::MAX)]
        } else {
            vec![('\0', '\t'), ('\x0b', char::MAX)]
        }
    }

    fn character(&mut self, character: char) -> Node {
        if self.flags.ignores_case && character.is_ascii_alphabetic() {
            let mut class = Class::new(vec![(character, character)]);
            class.ignore_case();
            self.class_node(class)
        } else {
            Node::character(character)
        }
    }

    fn class_node(&mut self, class: Class) -> Node {
        self.classes.push(class);
        Node::class(self.classes.len() - 1)
    }

    fn escape(&mut self) -> Parsed<Escape> {
        let letter = self.take()?;
        let escape = match letter {
            'x' => Escape::Char(self.code_point(2)?),
            'u' => Escape::Char(self.code_point(4)?),
            'U' => Escape::Char(self.code_point(8)?),
            'd' | 's' | 'w' | 'D' | 'S' | 'W' => {
                let mut class = Class::new(class::perl_ranges(letter.to_ascii_lowercase()));
                if letter.is_ascii_uppercase() {
                    class.negate();
                }

                Escape::Class(class.into_ranges())
            }
            'a' => Escape::Char('\x07'),
            'f' => Escape::Char('\x0c'),
            't' => Escape::Char('\t'),
            'n' => Escape::Char('\n'),
            'r' => Escape::Char('\r'),
            'v' => Escape::Char('\x0b'),
            'A' => Escape::Look(Look::TextStart),
            'z' => Escape::Look(Look::TextEnd),
            'b' => Escape::Look(self.word_boundary()?),
            'B' => Escape::Look(Look::NoWordBoundary),
            '<' => Escape::Look(Look::WordStart),
            '>' => Escape::Look(Look::WordEnd),
            other if other.is_ascii() && !other.is_ascii_alphanumeric() => Escape::Char(other),
            _ => return Err(PatternRefused),
        };

        Ok(escape)
    }

    /// `\b`, or a longer form such as `\b{start}`. The brace can also start a
    /// count, as in `\b{2}`.
    fn word_boundary(&mut self) -> Parsed<Look> {
        if self.peek() != Some('{') {
            return Ok(Look::WordBoundary);
        }

        let is_letter = |character: char| character.is_ascii_alphabetic() || character == '-';
        let brace = self.position;
        let first = self.advance_past_space().ok_or(PatternRefused)?;
        if !is_letter(first) {
            self.position = brace;
            return Ok(Look::WordBoundary);
        }

        let mut name = String::new();
        while let Some(letter) = self.peek().filter(|&letter| is_letter(letter)) {
            name.push(letter);
            self.advance_past_space();
        }

        if self.take()? != '}' {
            return Err(PatternRefused);
        }

        match name.as_str() {
            "start" => Ok(Look::WordStart),
            "end" => Ok(Look::WordEnd),
            "start-half" => Ok(Look::NoWordBefore),
            "end-half" => Ok(Look::NoWordAfter),
            _ => Err(PatternRefused),
        }
    }

    /// The character of `\x41`, `\u0041` or `\x{41}`.
    fn code_point(&mut self, digit_count: usize) -> Parsed<char> {
        self.skip_space();
        let has_braces = self.peek() == Some('{');
        if has_braces {
            self.advance_past_space();
        }

        let mut code = 0_u32;
        let mut read = 0;
        while has_braces || read < digit_count {
            let character = self.peek().ok_or(PatternRefused)?;
            if has_braces && character == '}' && read > 0 {
                break;
            }

            let digit = character.to_digit(16).ok_or(PatternRefused)?;
            code = code
                .checked_mul(16)
                .and_then(|high| high.checked_add(digit))
                .ok_or(PatternRefused)?;
            read += 1;
            self.advance_past_space();
        }

        if has_braces {
            self.advance_past_space();
        }

        char::from_u32(code).ok_or(PatternRefused)
    }

    fn class(&mut self) -> Parsed<Node> {
        let mut ranges = Vec::new();
        let mut next = self.advance_past_space();
        let is_negated = next == Some('^');
        if is_negated {
            next = self.advance_past_space();
        }

        while next == Some('-') {
            ranges.push(('-', '-'));
            next = self.advance_past_space();
        }

        if ranges.is_empty() && next == Some(']') {
            ranges.push((']', ']'));
            self.advance_past_space();
        }

        loop {
            self.skip_space();
            match self.peek().ok_or(PatternRefused)? {
                ']' => break,
                '[' => ranges.extend(self.named_class()?),
                // `&&`, `--` and `~~` combine classes elsewhere.
                sign @ ('&' | '-' | '~') if self.rest()[1..].starts_with(sign) => {
                    return Err(PatternRefused);
                }
                _ => self.class_range(&mut ranges)?,
            }
        }

        self.advance();
        let mut class = Class::new(ranges);
        if self.flags.ignores_case {
            class.ignore_case();
        }

        if is_negated {
            class.negate();
        }

        Ok(self.class_node(class))
    }

    fn class_range(&mut self, ranges: &mut Ranges) -> Parsed<()> {
        let first = self.class_item()?;
        self.skip_space();
        let is_range = self.peek() == Some('-') && !matches!(self.peek_second(), Some(']' | '-'));
        if !is_range {
            match first {
                Escape::Char(character) => ranges.push((character, character)),
                Escape::Class(inner) => ranges.extend(inner),
                Escape::Look(_) => return Err(PatternRefused),
            }

            return Ok(());
        }

        self.advance_past_space();
        match (first, self.class_item()?) {
            (Escape::Char(start), Escape::Char(end)) if start <= end => {
                ranges.push((start, end));
                Ok(())
            }
            _ => Err(PatternRefused),
        }
    }

    fn class_item(&mut self) -> Parsed<Escape> {
        match self.take()? {
            '\\' => self.escape(),
            character => Ok(Escape::Char(character)),
        }
    }

    /// `[:alpha:]` or `[:^alpha:]`, inside a class.
    fn named_class(&mut self) -> Parsed<Ranges> {
        let named = self.rest().strip_prefix("[:").ok_or(PatternRefused)?;
        let (name, _) = named.split_once(":]").ok_or(PatternRefused)?;
        self.position += name.len() + "[::]".len();

        let positive = name.strip_prefix('^').unwrap_or(name);
        let mut class = Class::new(class::named_ranges(positive).ok_or(PatternRefused)?);
        if positive.len() < name.len() {
            class.negate();
        }

        Ok(class.into_ranges())
    }
}

/// `text` without the white space and `#` comments it starts with.
fn without_space(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        let Some(comment) = text.strip_prefix('#') else {
            return text;
        };
        text = comment.split_once('\n').map_or("", |(_, after)| after);
    }
}
