//! The syntax tree of an M expression. [`Expr::read`] is the only way to a node's content and
//! marks it; the importer refuses a member with an unread node, so no argument is dropped.

use std::cell::Cell;

use crate::plan::CompareOp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Junction {
    And,
    Or,
}

#[derive(Debug)]
pub(crate) enum Kind {
    Null,
    Logical(bool),
    Number(f64),
    Text(String),
    Identifier(String),
    List(Vec<Expr>),
    Record(Vec<(String, Expr)>),
    /// The target is missing in `[name]` inside `each`.
    Field(Option<Box<Expr>>, String),
    Item(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Each(Box<Expr>),
    Let(Vec<(String, Expr)>, Box<Expr>),
    Not(Box<Expr>),
    Negate(Box<Expr>),
    Compare(CompareOp, Box<Expr>, Box<Expr>),
    /// A chain of one logical operator, flat however long it is.
    Junction(Junction, Vec<Expr>),
    Arithmetic(Box<Expr>, Box<Expr>),
    /// A primitive type such as `type text`. Every column holds null, so a `nullable` prefix
    /// adds nothing and is not kept.
    Type(String),
    Error(Box<Expr>),
}

type CallParts<'a> = (&'a str, &'a [Expr]);

#[derive(Debug)]
pub(crate) struct Expr {
    kind: Kind,
    is_read: Cell<bool>,
}

impl Expr {
    pub(crate) const fn new(kind: Kind) -> Self {
        Self {
            kind,
            is_read: Cell::new(false),
        }
    }

    /// The content of this node. The caller takes responsibility for it, but not for the nodes
    /// inside it, which stay unread until they are read themselves.
    pub(crate) fn read(&self) -> &Kind {
        self.is_read.set(true);
        &self.kind
    }

    pub(crate) fn call(&self) -> Option<CallParts<'_>> {
        let Kind::Call(function, arguments) = &self.kind else {
            return None;
        };
        let Kind::Identifier(name) = &function.kind else {
            return None;
        };

        self.is_read.set(true);
        function.is_read.set(true);
        Some((name, arguments))
    }

    pub(crate) fn call_of(&self, name: &str) -> Option<&[Self]> {
        if self.function_name() != name {
            return None;
        }

        self.call().map(|(_, arguments)| arguments)
    }

    /// The name to report for this expression: its function, or the name it is. It decides
    /// nothing about the content, so the node stays unread.
    pub(crate) fn function_name(&self) -> &str {
        match &self.kind {
            Kind::Identifier(name) => name,
            Kind::Call(function, _) => {
                if let Kind::Identifier(name) = &function.kind {
                    name
                } else {
                    "call"
                }
            }
            Kind::Null
            | Kind::Logical(_)
            | Kind::Number(_)
            | Kind::Text(_)
            | Kind::List(_)
            | Kind::Record(_)
            | Kind::Field(..)
            | Kind::Item(..)
            | Kind::Each(_)
            | Kind::Let(..)
            | Kind::Not(_)
            | Kind::Negate(_)
            | Kind::Compare(..)
            | Kind::Junction(..)
            | Kind::Arithmetic(..)
            | Kind::Type(_)
            | Kind::Error(_) => "expression",
        }
    }

    /// The function around the first node that was never read, or `None` when every node was.
    pub(crate) fn unread<'a>(&'a self, enclosing: &'a str) -> Option<&'a str> {
        if !self.is_read.get() {
            return Some(enclosing);
        }

        let inside = if matches!(self.kind, Kind::Call(..)) {
            self.function_name()
        } else {
            enclosing
        };
        let mut found = None;
        self.for_each_part(&mut |part| {
            if found.is_none() {
                found = part.unread(inside);
            }
        });
        found
    }

    pub(crate) fn for_each_name<'a>(&'a self, visit: &mut dyn FnMut(&'a str)) {
        if let Kind::Identifier(name) = &self.kind {
            visit(name);
        }

        self.for_each_part(&mut |part| part.for_each_name(visit));
    }

    pub(crate) fn local_names(&self) -> impl Iterator<Item = &str> {
        let bindings: &[(String, Self)] = if let Kind::Let(bindings, _) = &self.kind {
            bindings
        } else {
            &[]
        };
        bindings.iter().map(|binding| binding.0.as_str())
    }

    fn for_each_part<'a>(&'a self, visit: &mut dyn FnMut(&'a Self)) {
        match &self.kind {
            Kind::Null
            | Kind::Logical(_)
            | Kind::Number(_)
            | Kind::Text(_)
            | Kind::Identifier(_)
            | Kind::Type(_)
            | Kind::Field(None, _) => {}
            Kind::List(items) | Kind::Junction(_, items) => items.iter().for_each(visit),
            Kind::Record(fields) => fields.iter().map(|field| &field.1).for_each(visit),
            Kind::Let(bindings, result) => {
                bindings
                    .iter()
                    .map(|binding| &binding.1)
                    .for_each(&mut *visit);
                visit(result);
            }
            Kind::Call(function, arguments) => {
                visit(function);
                arguments.iter().for_each(visit);
            }
            Kind::Item(left, right)
            | Kind::Compare(_, left, right)
            | Kind::Arithmetic(left, right) => {
                visit(left);
                visit(right);
            }
            Kind::Field(Some(inner), _)
            | Kind::Each(inner)
            | Kind::Not(inner)
            | Kind::Negate(inner)
            | Kind::Error(inner) => visit(inner),
        }
    }
}
