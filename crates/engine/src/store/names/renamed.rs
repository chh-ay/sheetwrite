//! Formulas follow a defined name that gets another spelling. Each use goes on meaning the
//! definition that it meant, also where the new spelling alone would mean something else: a sheet's
//! own name comes before the workbook's, and a variable before both. A word that is called and is
//! spelled like a function always counts as the function, so that an undo can tell them apart.
//!
//! A formula of the workbook, such as that of a name, is read on every sheet. A word in it can mean
//! another name on each, and then no text keeps them all: it stays, and means the sheet's own name
//! or else the workbook's, as before.

use sheetwrite_base::same_name;
use sheetwrite_document::{ObjectScope, RenamedName, Spelling};

use crate::calc::{
    lookup_func, rewrite_names, sheet_name_needs_quotes, write_sheet_name, WrittenUse,
    WORKBOOK_QUALIFIER,
};
use crate::eval::custom::{is_custom_function, CustomFunctions};
use crate::sheet_handle::SheetHandle;
use crate::store::tabs::Tabs;

/// How a formula says which definition of a name it means.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `Rate`
    Alone,
    /// `Notes!Rate`
    OnSheet(SheetHandle),
    /// `[0]!Rate`, by which Excel's files name the workbook's own.
    OfWorkbook,
}

/// All names that got another spelling in one change, so that two can trade theirs.
#[derive(Clone, Copy)]
pub(in crate::store) struct RenamedNames<'a> {
    names: &'a [RenamedName],
    tabs: &'a Tabs,
    /// Those of the app.
    functions: Option<&'a CustomFunctions>,
}

/// The same names, called by marks that nobody types. A table can take the old spelling of a name
/// in the same change, and its own can go to the name. So the uses of the names are marked before
/// the formulas follow the tables, and get their new texts after that.
pub(in crate::store) fn marked(names: &[RenamedName]) -> Vec<RenamedName> {
    let marked = (0..).zip(names).map(|(number, name)| {
        let mut own = name.clone();
        own.old.name = format!("_sheetwrite.renamed.{number}");
        own
    });
    marked.collect()
}

/// A formula from between the two steps, as it was before.
pub(in crate::store) fn without_marks(
    text: &str,
    names: &[RenamedName],
    marked: &[RenamedName],
) -> String {
    let pairs = marked.iter().zip(names).rev();
    pairs.fold(text.to_owned(), |written, (mark, name)| {
        written.replace(&mark.old.name, &name.old.name)
    })
}

impl<'a> RenamedNames<'a> {
    pub(in crate::store) const fn new(
        names: &'a [RenamedName],
        tabs: &'a Tabs,
        functions: Option<&'a CustomFunctions>,
    ) -> Self {
        Self {
            names,
            tabs,
            functions,
        }
    }

    /// The formula with the new spellings; `None` when it uses none of these names. Without a
    /// sheet, it is one of the workbook, which every sheet can read.
    pub(in crate::store) fn rewrite(
        self,
        formula: &str,
        sheet: Option<SheetHandle>,
    ) -> Option<String> {
        if self.names.is_empty() {
            return None;
        }
        rewrite_names(formula, &|used| self.new_text(used, sheet))
    }

    /// The formula with the marks of [`marked`]; `None` when it uses none of these names.
    pub(in crate::store) fn with_marks(
        self,
        formula: &str,
        sheet: Option<SheetHandle>,
        marked: &[RenamedName],
    ) -> Option<String> {
        rewrite_names(formula, &|used| {
            let (written, scope) = self.definition(used, sheet)?;
            let mut names = self.names.iter().zip(marked);
            let (_, mark) = names
                .find(|(name, _)| name.scope == *scope && same_name(&name.old.name, used.name))?;
            Some(self.text(written, &mark.old.name))
        })
    }

    /// As [`Self::rewrite`], around a change of the tables in the same formula.
    pub(in crate::store) fn rewrite_around(
        self,
        formula: &str,
        sheet: Option<SheetHandle>,
        marked: &[RenamedName],
        follow_tables: impl FnOnce(&str) -> String,
    ) -> String {
        let with_marks = self.with_marks(formula, sheet, marked);
        let followed = follow_tables(with_marks.as_deref().unwrap_or(formula));
        let marks = RenamedNames::new(marked, self.tabs, self.functions);
        let after = marks.rewrite(&followed, sheet);
        after.unwrap_or(followed)
    }

    fn spelling(self, name: &str) -> Option<&'a Spelling> {
        let mut spellings = self.names.iter().flat_map(|own| [&own.old, &own.new]);
        spellings.find(|spelling| same_name(&spelling.name, name))
    }

    /// Whether `name` alone would be a function in the place of `used`.
    fn is_function(self, used: &WrittenUse<'_>, name: &str) -> bool {
        used.is_called && (lookup_func(name).is_some() || is_custom_function(self.functions, name))
    }

    /// The form of a use as it is written, and the definition that it meant before the change.
    fn definition(
        self,
        used: &WrittenUse<'_>,
        on: Option<SheetHandle>,
    ) -> Option<(Form, &'a ObjectScope)> {
        let defining = &self.spelling(used.name)?.before;
        let written = match used.sheet {
            None if self.is_function(used, used.name) => return None,
            None => Form::Alone,
            Some(WORKBOOK_QUALIFIER) => Form::OfWorkbook,
            Some(name) => Form::OnSheet(self.tabs.called(name)?),
        };
        let has_own = |scope: &ObjectScope| matches!(scope, ObjectScope::Sheet(_));
        if on.is_none() && written == Form::Alone && defining.iter().any(has_own) {
            return None;
        }
        Some((written, self.meant(defining, written, on)?))
    }

    /// Also a use of another name can need a new form: where a sheet's own name gets its spelling,
    /// or loses it.
    fn new_text(self, used: &WrittenUse<'_>, on: Option<SheetHandle>) -> Option<String> {
        let (written, scope) = self.definition(used, on)?;
        let defining = &self.spelling(used.name)?.before;
        let mut names = self.names.iter();
        let renamed =
            names.find(|name| name.scope == *scope && same_name(&name.old.name, used.name));
        // A sheet's own name comes or goes, and an undo does the opposite. Both have to leave the
        // text, or the undo wouldn't bring it back.
        if on.is_none() && renamed.is_none() && !matches!(written, Form::OnSheet(_)) {
            return None;
        }
        let new_name = renamed.map_or(used.name, |name| &name.new.name);
        let defining_then = &self.spelling(new_name)?.after;

        let form = |scopes: &[ObjectScope], spelling: &str| {
            let is_taken = used.is_variable(spelling) || self.is_function(used, spelling);
            self.form_of(scope, scopes, is_taken, on)
        };
        // A sheet that somebody typed without need stays. One that was needed follows the need, so
        // that an undo brings the old text back.
        let was_needed = written == Form::Alone || form(defining, used.name) == Some(written);
        let stays = !was_needed && self.meant(defining_then, written, on) == Some(scope);
        let new_form = if stays {
            written
        } else {
            form(defining_then, new_name)?
        };
        let is_same = renamed.is_none() && new_form == written;
        (!is_same).then(|| self.text(new_form, new_name))
    }

    /// The definition that a use means, of those in the scopes `defining`.
    fn meant(
        self,
        defining: &[ObjectScope],
        form: Form,
        on: Option<SheetHandle>,
    ) -> Option<&ObjectScope> {
        let read_on = match form {
            Form::Alone => on,
            Form::OnSheet(sheet) => Some(sheet),
            Form::OfWorkbook => None,
        };
        let sheet_id = read_on.and_then(|sheet| self.tabs.id(sheet));
        let mut scopes = defining.iter();
        let own = scopes.find(|scope| match scope {
            ObjectScope::Sheet(of) => Some(of) == sheet_id,
            ObjectScope::Workbook => false,
        });
        let mut others = defining.iter();
        own.or_else(|| others.find(|scope| matches!(scope, ObjectScope::Workbook)))
    }

    /// The form that means the definition of `scope` in a formula on the sheet `on`. It never names
    /// a sheet that the name doesn't belong to: that reads like a link to the sheet, and would mean
    /// another name once the sheet gets one of its own.
    fn form_of(
        self,
        scope: &ObjectScope,
        defining: &[ObjectScope],
        is_taken: bool,
        on: Option<SheetHandle>,
    ) -> Option<Form> {
        let means = |form: Form| self.meant(defining, form, on) == Some(scope);
        // Each sheet reads a formula of the workbook as its own.
        let means_it_everywhere = on.is_some() || defining.iter().all(|other| other == scope);
        if !is_taken && means_it_everywhere && means(Form::Alone) {
            return Some(Form::Alone);
        }

        match scope {
            ObjectScope::Sheet(sheet_id) => self.tabs.with_id(sheet_id).map(Form::OnSheet),
            ObjectScope::Workbook => Some(Form::OfWorkbook),
        }
    }

    fn text(self, form: Form, name: &str) -> String {
        let mut text = String::new();
        match form {
            Form::Alone => {}
            Form::OnSheet(sheet) => {
                let sheet_name = &self.tabs.names()[sheet];
                write_sheet_name(sheet_name, sheet_name_needs_quotes(sheet_name), &mut text);
                text.push('!');
            }
            Form::OfWorkbook => {
                text.push_str(WORKBOOK_QUALIFIER);
                text.push('!');
            }
        }
        text.push_str(name);
        text
    }
}
