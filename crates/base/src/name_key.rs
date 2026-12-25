//! When two spellings are the same name, as recorded in Excel 16.0 (build 20625). There are
//! two rules: one for tables, columns and defined names, and one for sheets and for the names
//! in LET and LAMBDA. Each has its own type of key, and neither can stand in for the other.
//!
//! Every screen that shows a workbook has to follow the same rules: which name is taken
//! decides what a new one is called. A change of them needs a version in the document.

use crate::text_order::push_text_key;

/// The same for all spellings of the name of a table, a column or a defined name. They are
/// one name when Excel's `=` calls their texts equal, as `Maße` and `MASSE`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameKey(Box<[u8]>);

/// The same for all spellings of the name of a sheet. Only the letter case is ignored, so
/// both ways to write `é`, in one character or in two, are two sheets.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SheetNameKey(Box<str>);

impl NameKey {
    #[must_use]
    pub const fn heap_bytes(&self) -> usize {
        self.0.len()
    }
}

impl SheetNameKey {
    #[must_use]
    pub const fn heap_bytes(&self) -> usize {
        self.0.len()
    }
}

#[must_use]
pub fn name_key(name: &str) -> NameKey {
    let mut key = Vec::with_capacity(name.len() + 1);
    if name.contains(['ﬅ', 'ǆ', 'ǅ', 'Ǆ']) {
        // Excel sorts them as `st` and `dz`. In names they are what they are written with, as
        // recorded: the long s is no `s`, and the accent counts.
        let written_out = name.replace('ﬅ', "ſt").replace(['ǆ', 'ǅ', 'Ǆ'], "dž");
        push_text_key(&written_out, &mut key);
    } else {
        push_text_key(name, &mut key);
    }
    NameKey(key.into_boxed_slice())
}

/// Whether [`name_key`] gives both the same key, without building it for ASCII names.
#[must_use]
pub fn same_name(one: &str, other: &str) -> bool {
    if one.is_ascii() && other.is_ascii() {
        return one.eq_ignore_ascii_case(other);
    }

    name_key(one) == name_key(other)
}

/// Whether a LET or LAMBDA declares `one` where its formula uses `other`. Only the letter case
/// is ignored: `Maße` and `MASSE` are one table, but two of these names.
#[must_use]
pub fn same_local_name(one: &str, other: &str) -> bool {
    if one.is_ascii() && other.is_ascii() {
        return one.eq_ignore_ascii_case(other);
    }

    small_letters(one) == small_letters(other)
}

/// For a sheet of another workbook, the folder before `[` is left out, so
/// `C:\Reports\[Budget.xlsx]Annual` finds the link `[Budget.xlsx]Annual`.
#[must_use]
pub fn sheet_name_key(name: &str) -> SheetNameKey {
    let book_and_sheet = name.rfind('[').map_or(name, |start| &name[start..]);

    SheetNameKey(small_letters(book_and_sheet).into_boxed_str())
}

fn small_letters(name: &str) -> String {
    // ASCII names, the common case, fold byte by byte.
    if name.is_ascii() {
        return name.to_ascii_lowercase();
    }

    let letters = name.chars().flat_map(char::to_lowercase);
    letters.map(one_small_letter).collect()
}

/// Two small letters that Excel takes for another form of the usual one.
const fn one_small_letter(letter: char) -> char {
    match letter {
        'ς' => 'σ',
        'ϵ' => 'ε',
        _ => letter,
    }
}
