//! Writes elements, so that no caller spells a tag, escapes a text or forgets an end. The cells of a
//! sheet have a faster way of their own, in `sheet/written_cell.rs`, and
//! `sheet/changed_cells/elements.rs` copies tags of the changed file with their prefix.

use std::fmt::Write as _;

use sheetwrite_base::a1_notation::write_area;
use sheetwrite_base::Area;

use super::text::push_escaped;
use super::XML_DECLARATION;
use crate::distinct_texts::DistinctTexts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Attribute,
    Content,
}

pub(crate) trait XmlValue {
    fn push_to(self, xml: &mut String, place: Place);
}

impl XmlValue for &str {
    fn push_to(self, xml: &mut String, _: Place) {
        push_escaped(xml, self);
    }
}

impl XmlValue for bool {
    fn push_to(self, xml: &mut String, _: Place) {
        xml.push(if self { '1' } else { '0' });
    }
}

impl XmlValue for Area {
    fn push_to(self, xml: &mut String, _: Place) {
        write_area(self, xml);
    }
}

macro_rules! whole_numbers {
    ($($number:ty),*) => {$(
        impl XmlValue for $number {
            fn push_to(self, xml: &mut String, _: Place) {
                _ = write!(xml, "{self}");
            }
        }
    )*};
}
whole_numbers!(u8, i8, u32, usize);

/// An element that takes attributes. It ends by itself when it goes out of scope.
pub(crate) struct OpenTag<'x>(Unfinished<'x>);

/// An element that takes content. It ends by itself when it goes out of scope.
pub(crate) struct Element<'x>(Unfinished<'x>);

struct Unfinished<'x> {
    xml: &'x mut String,
    name: &'static str,
    has_content: bool,
    is_left_open: bool,
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if self.is_left_open {
            return;
        }

        if self.has_content {
            self.xml.push_str("</");
            self.xml.push_str(self.name);
            self.xml.push('>');
        } else {
            self.xml.push_str("/>");
        }
    }
}

impl Unfinished<'_> {
    fn content(&mut self) -> &mut String {
        if !self.has_content {
            self.xml.push('>');
            self.has_content = true;
        }

        self.xml
    }
}

impl<'x> OpenTag<'x> {
    pub(crate) fn new(xml: &'x mut String, name: &'static str) -> Self {
        xml.push('<');
        xml.push_str(name);
        Self(Unfinished {
            xml,
            name,
            has_content: false,
            is_left_open: false,
        })
    }

    /// The first element of a part.
    pub(crate) fn root(xml: &'x mut String, name: &'static str) -> Self {
        xml.push_str(XML_DECLARATION);
        Self::new(xml, name)
    }

    pub(crate) fn attribute(self, name: &str, value: impl XmlValue) -> Self {
        let xml = &mut *self.0.xml;
        xml.push(' ');
        xml.push_str(name);
        xml.push_str("=\"");
        value.push_to(xml, Place::Attribute);
        xml.push('"');
        self
    }

    pub(crate) fn optional_attribute(self, name: &str, value: Option<impl XmlValue>) -> Self {
        match value {
            Some(known) => self.attribute(name, known),
            None => self,
        }
    }

    /// Attributes that another writer made, each with a space before it.
    pub(crate) fn attribute_piece(self, attributes: &str) -> Self {
        self.0.xml.push_str(attributes);
        self
    }

    pub(crate) fn content(self) -> Element<'x> {
        Element(self.0)
    }

    pub(crate) fn text(mut self, value: impl XmlValue) {
        value.push_to(self.0.content(), Place::Content);
    }
}

impl Element<'_> {
    /// Ends it before its scope does.
    pub(crate) fn end(self) {}

    pub(crate) fn child(&mut self, name: &'static str) -> OpenTag<'_> {
        OpenTag::new(self.0.content(), name)
    }

    pub(crate) fn fixed(&mut self, xml: &'static str) {
        self.0.content().push_str(xml);
    }

    /// XML that another writer made. It isn't checked.
    pub(crate) fn piece(&mut self, xml: &str) {
        if !xml.is_empty() {
            self.0.content().push_str(xml);
        }
    }

    /// For the functions of `sheet/written_cell.rs`.
    pub(crate) fn cell_content(&mut self) -> &mut String {
        self.0.content()
    }

    /// For content that comes later, when what is written so far may be gone from memory.
    pub(crate) fn leave_open(mut self) -> LeftOpen {
        self.0.content();
        self.0.is_left_open = true;
        LeftOpen(self.0.name)
    }
}

#[must_use = "its element needs an end"]
pub(crate) struct LeftOpen(&'static str);

impl LeftOpen {
    pub(crate) const fn resume(self, xml: &mut String) -> Element<'_> {
        Element(Unfinished {
            xml,
            name: self.0,
            has_content: true,
            is_left_open: false,
        })
    }
}

/// Elements of one name, each kept once, such as the fonts of a workbook.
#[derive(Debug, Clone)]
pub(crate) struct DistinctElements {
    name: &'static str,
    listed: DistinctTexts,
}

impl DistinctElements {
    pub(crate) fn new(name: &'static str) -> Self {
        Self {
            name,
            listed: DistinctTexts::default(),
        }
    }

    pub(crate) fn place_of(&mut self, write: impl FnOnce(OpenTag<'_>)) -> u32 {
        self.listed.index_of(&self.spell(write))
    }

    /// Adds an element whose place no equal element gets.
    pub(crate) fn add_apart(&mut self, write: impl FnOnce(OpenTag<'_>)) {
        self.listed.add_apart(&self.spell(write));
    }

    pub(crate) fn find(&self, write: impl FnOnce(OpenTag<'_>)) -> Option<u32> {
        self.listed.find(&self.spell(write))
    }

    fn spell(&self, write: impl FnOnce(OpenTag<'_>)) -> String {
        let mut xml = String::new();
        write(OpenTag::new(&mut xml, self.name));
        xml
    }

    pub(crate) const fn len(&self) -> usize {
        self.listed.len()
    }

    /// Ends `list` with the count of the elements and all of them.
    pub(crate) fn write_into(&self, list: OpenTag<'_>) {
        let mut element = list.attribute("count", self.len()).content();
        element.0.content().push_str(self.listed.joined());
    }
}

#[cfg(test)]
mod tests;
