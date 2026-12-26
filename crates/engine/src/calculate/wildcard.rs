//! Excel wildcard patterns, shared by criteria, lookups, `SEARCH` and Find. `*` matches any run of
//! characters and `?` exactly one UTF-16 unit, so an emoji takes `??`. Characters compare without
//! case one code point at a time. Excel reads `~` in two ways, see [`Tilde`] (verified in Excel
//! 16.0.20625).

use crate::value::types::FormulaError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Literal(char),
    AnyOne,
    AnyMany,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tilde {
    /// `~` makes the next `*`, `?` or `~` literal and stays before anything else.
    Criteria,
    /// Lookups and `SEARCH`: `~` escapes any character, and a final `~` is dropped.
    Lookup,
}

#[derive(Debug)]
pub(crate) struct Wildcard {
    tokens: Vec<Token>,
    has_wildcards: bool,
}

impl Wildcard {
    /// Fails with `#NUM!` when its tokens cannot be allocated, as for a pattern of millions of
    /// characters on a nearly full WebAssembly memory.
    pub(crate) fn parse(pattern: &str) -> Result<Self, FormulaError> {
        Self::parse_with(pattern, Tilde::Criteria)
    }

    pub(crate) fn parse_lookup(pattern: &str) -> Result<Self, FormulaError> {
        Self::parse_with(pattern, Tilde::Lookup)
    }

    fn parse_with(pattern: &str, tilde: Tilde) -> Result<Self, FormulaError> {
        let mut tokens = Vec::new();
        tokens.try_reserve_exact(pattern.chars().count())?;
        let mut has_wildcards = false;
        let mut chars = pattern.chars().peekable();
        while let Some(character) = chars.next() {
            match character {
                '~' => match (chars.peek().copied(), tilde) {
                    (Some(literal @ ('*' | '?' | '~')), _) | (Some(literal), Tilde::Lookup) => {
                        has_wildcards = true;
                        chars.next();
                        tokens.push(Token::Literal(literal));
                    }
                    (None, Tilde::Lookup) => has_wildcards = true,
                    (_, Tilde::Criteria) => tokens.push(Token::Literal('~')),
                },
                '*' => {
                    has_wildcards = true;
                    let starts_run = tokens.last() != Some(&Token::AnyMany);
                    tokens.extend(starts_run.then_some(Token::AnyMany));
                }
                '?' => {
                    has_wildcards = true;
                    tokens.push(Token::AnyOne);
                }
                literal => tokens.push(Token::Literal(literal)),
            }
        }
        Ok(Self {
            tokens,
            has_wildcards,
        })
    }

    /// Criteria compare a pattern without them as a plain value instead.
    pub(crate) const fn has_wildcards(&self) -> bool {
        self.has_wildcards
    }

    /// Matches as if the pattern began and ended with `*`. Returns `None` when the two extra tokens
    /// cannot be allocated.
    pub(crate) fn within_text(mut self) -> Option<Self> {
        self.tokens.try_reserve_exact(2).ok()?;
        if self.tokens.first() != Some(&Token::AnyMany) {
            self.tokens.insert(0, Token::AnyMany);
        }
        if self.tokens.last() != Some(&Token::AnyMany) {
            self.tokens.push(Token::AnyMany);
        }
        Some(self)
    }

    pub(super) fn matches(&self, text: &str) -> bool {
        first_match(
            &self.tokens,
            text,
            0,
            Anchor::Whole,
            characters_equal_ignore_case,
        )
        .is_some()
    }

    /// With `match_case`, letters compare as written, as in Find's "Match case".
    pub(crate) fn matches_with_case(&self, text: &str, match_case: bool) -> bool {
        if match_case {
            first_match(&self.tokens, text, 0, Anchor::Whole, |left, right| {
                left == right
            })
            .is_some()
        } else {
            self.matches(text)
        }
    }

    /// The byte offset of the first match at or after byte `start`. It takes at most one pass over
    /// the text per token.
    pub(super) fn find(&self, text: &str, start: usize) -> Option<usize> {
        first_match(
            &self.tokens,
            text,
            start,
            Anchor::Search,
            characters_equal_ignore_case,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Whole,
    /// The pattern may begin at any character and stop before the end.
    Search,
}

/// A byte offset, and whether the first UTF-16 unit of the emoji there is already matched by a `?`
/// or `*`.
#[derive(Clone, Copy)]
struct Place {
    byte: usize,
    half: bool,
}

impl Place {
    /// `None` at the end of `text`.
    fn next_unit(self, text: &str) -> Option<Self> {
        let character = text[self.byte..].chars().next()?;
        Some(if character.len_utf16() == 2 && !self.half {
            Self {
                byte: self.byte,
                half: true,
            }
        } else {
            Self {
                byte: self.byte + character.len_utf8(),
                half: false,
            }
        })
    }
}

/// Matches with one remembered `*`: on a mismatch, that star takes one more UTF-16 unit and
/// matching resumes after it. Before the pattern's first `*`, a search moves its beginning one
/// character on instead, so the match found begins at the first possible character, which this
/// returns.
fn first_match(
    tokens: &[Token],
    text: &str,
    start: usize,
    anchor: Anchor,
    equal: impl Fn(char, char) -> bool,
) -> Option<usize> {
    let mut begin = start;
    let mut token_index = 0usize;
    let mut at = Place {
        byte: start,
        half: false,
    };
    // The token after the last `*` and the place that star has reached.
    let mut star: Option<(usize, Place)> = None;
    loop {
        let advanced = match tokens.get(token_index) {
            None if anchor == Anchor::Search || (at.byte == text.len() && !at.half) => {
                return Some(begin);
            }
            None => None,
            Some(Token::AnyMany) => {
                token_index += 1;
                star = Some((token_index, at));
                continue;
            }
            Some(Token::AnyOne) => at.next_unit(text),
            Some(Token::Literal(expected)) => text[at.byte..]
                .chars()
                .next()
                .filter(|character| !at.half && equal(*character, *expected))
                .map(|character| Place {
                    byte: at.byte + character.len_utf8(),
                    half: false,
                }),
        };
        if let Some(next) = advanced {
            at = next;
            token_index += 1;
            continue;
        }

        if let Some((retry_token, reached)) = star {
            let next = reached.next_unit(text)?;
            star = Some((retry_token, next));
            token_index = retry_token;
            at = next;
        } else if anchor == Anchor::Search {
            begin += text[begin..].chars().next()?.len_utf8();
            token_index = 0;
            at = Place {
                byte: begin,
                half: false,
            };
        } else {
            return None;
        }
    }
}

fn characters_equal_ignore_case(left: char, right: char) -> bool {
    if left.is_ascii() && right.is_ascii() {
        return left.eq_ignore_ascii_case(&right);
    }
    left == right
        || left.to_lowercase().eq(right.to_lowercase())
        || left.to_uppercase().eq(right.to_uppercase())
}
