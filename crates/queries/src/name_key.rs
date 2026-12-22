//! Names compared as core compares them: each name in Unicode normalization form C (NFC), then
//! letter case ignored in every alphabet. Table headers compare in upper case, as core's
//! `formulaNameKey` does, and query names in lower case, as core's saved-query check does.

use std::borrow::Cow;
use std::cmp::Ordering;

/// `name` in NFC. ASCII text is already in that form, so a plain name never leaves the engine.
pub(crate) fn nfc(name: &str) -> Cow<'_, str> {
    if name.is_ascii() {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(host::normalized(name))
    }
}

/// Orders two NFC names as if every character were upper-cased. Compares the characters without
/// building upper-case copies.
pub(crate) fn compare_upper(left: &str, right: &str) -> Ordering {
    left.chars()
        .flat_map(char::to_uppercase)
        .cmp(right.chars().flat_map(char::to_uppercase))
}

/// The positions `0..count` in the order that `compare` gives them. It takes the comparison as a
/// trait object so that every caller shares one copy of the sort, which is about 8 KB of
/// WebAssembly.
pub(crate) fn sorted_positions(
    count: usize,
    compare: &dyn Fn(usize, usize) -> Ordering,
) -> Vec<usize> {
    let mut positions: Vec<usize> = (0..count).collect();
    positions.sort_unstable_by(|left, right| compare(*left, *right));
    positions
}

/// Finds names in a list without comparing each with every other.
pub(crate) struct NameIndex<'a> {
    names: &'a [&'a str],
    order: Vec<usize>,
}

impl<'a> NameIndex<'a> {
    pub(crate) fn new(names: &'a [&'a str]) -> Self {
        let order = sorted_positions(names.len(), &|left, right| {
            names.get(left).cmp(&names.get(right))
        });
        Self { names, order }
    }

    /// A position of `name` in the list; which one, when the list repeats it, is open.
    pub(crate) fn position(&self, name: &str) -> Option<usize> {
        let found = self
            .order
            .binary_search_by(|position| self.names.get(*position).copied().cmp(&Some(name)))
            .ok()?;
        self.order.get(found).copied()
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        self.position(name).is_some()
    }

    pub(crate) fn has_repeated(&self) -> bool {
        self.order.windows(2).any(
            |pair| matches!(pair, [left, right] if self.names.get(*left) == self.names.get(*right)),
        )
    }
}

/// Whether two NFC names are equal once every character is lower-cased. Compares the
/// characters without building lower-case copies.
pub(crate) fn same_lower(left: &str, right: &str) -> bool {
    left.chars()
        .flat_map(char::to_lowercase)
        .eq(right.chars().flat_map(char::to_lowercase))
}

/// The engine runs in JavaScript, whose `String.prototype.normalize` holds the Unicode tables,
/// so the WebAssembly module carries none.
#[cfg(target_arch = "wasm32")]
mod host {
    use wasm_bindgen::prelude::{wasm_bindgen, JsValue};
    use wasm_bindgen::JsCast;

    #[wasm_bindgen]
    extern "C" {
        /// A JavaScript string, for its `normalize` method.
        type JsText;

        #[wasm_bindgen(method, js_name = normalize)]
        fn normalize(this: &JsText, form: &str) -> String;
    }

    /// `name` in NFC, from the host.
    #[cold]
    #[inline(never)]
    pub(super) fn normalized(name: &str) -> String {
        JsValue::from_str(name)
            .unchecked_into::<JsText>()
            .normalize("NFC")
    }
}

/// Native builds run only the tests, so they take the Unicode tables from a crate that the
/// WebAssembly build does not link.
#[cfg(not(target_arch = "wasm32"))]
mod host {
    use unicode_normalization::UnicodeNormalization;

    /// `name` in NFC.
    pub(super) fn normalized(name: &str) -> String {
        name.nfc().collect()
    }
}
