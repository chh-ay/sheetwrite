//! The area that an array formula entered with Ctrl+Shift+Enter fills. It is
//! kept in the formula's tree, so whatever moves, copies or rebinds the tree
//! keeps it.

use super::*;

/// The rows and columns an array formula fills, from its own cell on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ArraySize {
    pub(crate) rows: u32,
    pub(crate) columns: u32,
}

impl Ast {
    /// This formula as one whose result fills `size`.
    pub(crate) fn filling(self, size: ArraySize) -> Self {
        let arguments = vec![
            self,
            Self::Num(f64::from(size.rows)),
            Self::Num(f64::from(size.columns)),
        ];
        Self::call(Func::ArrayArea, arguments.into())
    }

    /// The area this formula fills, when it was entered with
    /// Ctrl+Shift+Enter.
    pub(crate) fn array_size(&self) -> Option<ArraySize> {
        let Self::Func(Func::ArrayArea, arguments, _) = self else {
            return None;
        };

        array_size_of(arguments)
    }
}

/// The size in the arguments of [`Func::ArrayArea`].
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::as_conversions,
    reason = "`Ast::filling` wrote both numbers from a `u32`"
)]
pub(crate) fn array_size_of(arguments: &[Ast]) -> Option<ArraySize> {
    let [_, Ast::Num(rows), Ast::Num(columns)] = arguments else {
        return None;
    };

    Some(ArraySize {
        rows: *rows as u32,
        columns: *columns as u32,
    })
}
