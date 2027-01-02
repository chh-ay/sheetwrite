//! The names that LET and LAMBDA declare in the text of a formula, as Excel shows it or as a file
//! spells it.

use sheetwrite_base::{is_in_name, same_local_name};

use super::{identifier, is_qualified, Spanned, Tok, TokenSpan};

/// The prefix of a LAMBDA parameter that a call can leave out, where it is
/// declared: Excel shows `_xlop.b` as `[b]`, and its uses are `_xlpm.b`.
pub(crate) const OPTIONAL_PREFIX: &str = "_xlop.";

/// A name as Excel shows it, without the prefixes of a file.
pub(crate) fn strip_prefix(name: &str) -> &str {
    let mut bare = name;
    for prefix in ["_xlfn.", "_xlws.", "_xlpm.", OPTIONAL_PREFIX, "_xleta."] {
        if bare
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            bare = &bare[prefix.len()..];
        }
    }
    bare
}

pub(crate) struct Binding<'a> {
    pub(crate) name: &'a str,
    pub(crate) declaration: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) given: Given,
}

/// Where a name of a `LET` or `LAMBDA` gets its value.
#[derive(Clone, Copy)]
pub(crate) enum Given {
    /// The argument after a name of a `LET`.
    Value(TokenSpan),
    /// Whatever the `LAMBDA` is called with.
    Parameter,
}

impl Binding<'_> {
    /// Whether the token at `index` can use the name.
    pub(crate) fn covers(&self, index: usize) -> bool {
        (self.start..self.end).contains(&index)
    }
}

struct Frame {
    start: usize,
    arguments: Vec<(usize, usize)>,
    argument_start: usize,
}

/// Pushes to `bindings` the names that a `LAMBDA` (when `lambda`) or `LET`
/// call, which ends at token `end`, declares with its `arguments`: each
/// parameter, or each name of a `LET` pair, as one token. A name is in
/// scope from the next argument after its value (the body, for a
/// `LAMBDA`) to the end of the call.
fn push_bindings<'a>(
    bindings: &mut Vec<Binding<'a>>,
    tokens: &'a [Spanned<'_>],
    arguments: &[(usize, usize)],
    lambda: bool,
    end: usize,
) {
    let Some(body) = arguments.last() else {
        return;
    };
    for (position, &(start, stop)) in arguments.iter().enumerate().take(arguments.len() - 1) {
        if (!lambda && position % 2 != 0) || stop != start + 1 {
            continue;
        }
        let optional = lambda.then(|| optional_parameter(&tokens[start])).flatten();
        let Some(parameter) = identifier(&tokens[start]).or(optional) else {
            continue;
        };
        let scope_start = if lambda {
            body.0
        } else {
            arguments
                .get(position + 2)
                .map_or(end, |argument| argument.0)
        };
        let given = if lambda {
            Given::Parameter
        } else {
            Given::Value(arguments[position + 1])
        };

        bindings.push(Binding {
            name: strip_prefix(parameter),
            declaration: start,
            start: scope_start,
            end,
            given,
        });
    }
}

pub(crate) fn bindings<'a>(tokens: &'a [Spanned<'_>]) -> Vec<Binding<'a>> {
    if !tokens.iter().any(|token| {
        identifier(token).is_some_and(|name| {
            let bare = strip_prefix(name);
            bare.eq_ignore_ascii_case("LAMBDA") || bare.eq_ignore_ascii_case("LET")
        })
    }) {
        return Vec::new();
    }
    let mut frames: Vec<Frame> = Vec::new();
    let mut bindings = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.tok {
            Ok(Tok::LParen | Tok::LBrace) => frames.push(Frame {
                start: index,
                arguments: Vec::new(),
                argument_start: index + 1,
            }),
            Ok(Tok::Comma | Tok::Semicolon) => {
                if let Some(frame) = frames.last_mut() {
                    frame.arguments.push((frame.argument_start, index));
                    frame.argument_start = index + 1;
                }
            }
            Ok(Tok::RParen | Tok::RBrace) => {
                let Some(mut frame) = frames.pop() else {
                    continue;
                };
                frame.arguments.push((frame.argument_start, index));
                // `[0]!Let(x,1)` calls a defined name.
                let called = frame.start.checked_sub(1);
                let Some(name) = called
                    .filter(|&index| !is_qualified(tokens, index))
                    .and_then(|index| identifier(&tokens[index]))
                else {
                    continue;
                };
                let bare_name = strip_prefix(name);
                let lambda = bare_name.eq_ignore_ascii_case("LAMBDA");
                if !lambda && !bare_name.eq_ignore_ascii_case("LET") {
                    continue;
                }
                push_bindings(&mut bindings, tokens, &frame.arguments, lambda, index);
            }
            _ => {}
        }
    }
    bindings
}

/// The name of a LAMBDA parameter in brackets, `[b]`, which a call can leave
/// out.
pub(crate) fn optional_parameter<'a>(token: &'a Spanned<'_>) -> Option<&'a str> {
    let Ok(Tok::Structured(text)) = &token.tok else {
        return None;
    };
    let name = text.strip_prefix('[')?.strip_suffix(']')?.trim();
    name.chars()
        .all(|character| character == '_' || is_in_name(character))
        .then_some(name)
}

/// Whether token `index` is the LET or LAMBDA name `name`.
pub(crate) fn is_declared(bindings: &[Binding<'_>], index: usize, name: &str) -> bool {
    bindings.iter().any(|binding| {
        same_local_name(binding.name, name)
            && (binding.declaration == index || binding.covers(index))
    })
}
