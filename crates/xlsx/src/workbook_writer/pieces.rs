//! XML and parts that another writer made, for what this crate doesn't write itself.

use std::borrow::Cow;

use rustc_hash::FxHashMap;

use crate::error::{PackageFault, Result};
use crate::package::relationships::Target;

/// Stands around the name of a relationship where its XML needs the id. XML can't hold it.
const MARK: char = '\u{1}';

/// Something that the XML of a part refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRelationship {
    /// In XML, `\u{1}chart\u{1}` becomes the id of the relationship named `chart`.
    pub name: String,
    /// A URI.
    pub kind: String,
    pub target: Target,
}

/// The elements of a sheet beside its cells, in the order of the file format.
#[derive(Debug, Clone, Default)]
pub struct SheetPieces {
    /// `<sheetPr>`.
    pub properties: String,
    /// From `<sheetViews>` to `<cols>`.
    pub before_cells: String,
    /// From `<sheetCalcPr>` to `<controls>`.
    pub after_cells: String,
    /// The content of `<extLst>`.
    pub extensions: String,
    pub relationships: Vec<NewRelationship>,
}

/// The elements of `workbook.xml` beside its sheets, in the order of the file format.
#[derive(Debug, Clone, Default)]
pub struct WorkbookPieces {
    /// `<bookViews>`.
    pub views: String,
    /// More `<externalReference>` elements, before those of [`crate::NewWorkbook`].
    pub external_references: String,
    /// More `<definedName>` elements.
    pub names: String,
    /// The attributes of `<calcPr>`, each with a space before it.
    pub calculation: String,
    /// `<pivotCaches>` and what follows it.
    pub after_calculation: String,
    pub relationships: Vec<NewRelationship>,
    /// What the package itself refers to besides its workbook, such as its properties.
    pub of_package: Vec<NewRelationship>,
}

/// The ids of relationships by their names.
#[derive(Debug, Default)]
pub(super) struct Ids(FxHashMap<String, String>);

impl Ids {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Fails for a name that is there twice, because its marks would be ambiguous.
    pub(super) fn insert(&mut self, name: &str, id: String) -> Result<()> {
        match self.0.insert(name.to_owned(), id) {
            Some(_) => Err(PackageFault::Relationship.into()),
            None => Ok(()),
        }
    }

    /// The XML with an id for each marked name.
    pub(super) fn put_into<'x>(&self, xml: &'x str) -> Result<Cow<'x, str>> {
        if !xml.contains(MARK) {
            return Ok(Cow::Borrowed(xml));
        }

        let mut numbered = String::with_capacity(xml.len());
        let mut pieces = xml.split(MARK);
        numbered.extend(pieces.next());
        while let Some(name) = pieces.next() {
            let id = self.0.get(name).ok_or(PackageFault::Relationship)?;
            // A name without its second mark has nothing after it.
            let after = pieces.next().ok_or(PackageFault::Relationship)?;
            numbered.push_str(id);
            numbered.push_str(after);
        }

        Ok(Cow::Owned(numbered))
    }
}

#[cfg(test)]
mod tests {
    use super::Ids;

    #[test]
    fn marked_names_become_ids() {
        let mut ids = Ids::default();
        ids.insert("chart", "rId7".to_owned()).unwrap();
        ids.insert("notes", "rId8".to_owned()).unwrap();

        let numbered = |xml| ids.put_into(xml).map(std::borrow::Cow::into_owned).ok();
        assert_eq!(numbered("<a/>").as_deref(), Some("<a/>"));
        assert_eq!(
            numbered("<a id=\"\u{1}chart\u{1}\"/><b id=\"\u{1}notes\u{1}\"/>").as_deref(),
            Some("<a id=\"rId7\"/><b id=\"rId8\"/>")
        );
        assert_eq!(numbered("\u{1}other\u{1}"), None);
        assert_eq!(numbered("\u{1}chart"), None);
        assert!(ids.insert("chart", "rId9".to_owned()).is_err());
    }
}
