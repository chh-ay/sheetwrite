//! XML being written element by element, for the small parts of a workbook.
//! A worksheet's rows are written by `sheet::writer`, which does without the
//! bookkeeping.

use crate::error::Result;
use crate::number::{push_number, push_whole, NumberText};
use crate::xml::text::push_escaped;

/// A part's XML so far.
#[derive(Debug)]
pub(crate) struct Markup {
    xml: Vec<u8>,
    number_text: NumberText,
    /// Whether the last start tag still waits for its `>`: an element that
    /// gets no content closes itself.
    in_tag: bool,
}

impl Markup {
    /// XML that starts with `prologue`; numbers that are not whole are
    /// spelled by `number_text`.
    pub(crate) fn new(prologue: &str, number_text: NumberText) -> Self {
        Self::after(prologue.as_bytes().to_vec(), number_text)
    }

    /// XML that goes on after `xml`, which ends outside a tag.
    pub(crate) const fn after(xml: Vec<u8>, number_text: NumberText) -> Self {
        Self {
            xml,
            number_text,
            in_tag: false,
        }
    }

    /// The XML written.
    pub(crate) fn finish(mut self) -> Vec<u8> {
        self.close_tag();
        self.xml
    }

    /// Opens an element; its attributes follow, then its content.
    pub(crate) fn start(&mut self, name: &str) {
        self.close_tag();
        self.xml.push(b'<');
        self.xml.extend_from_slice(name.as_bytes());
        self.in_tag = true;
    }

    /// Closes the innermost open element, which is `name`.
    pub(crate) fn end(&mut self, name: &str) {
        if self.in_tag {
            self.xml.extend_from_slice(b"/>");
            self.in_tag = false;
        } else {
            self.xml.extend_from_slice(b"</");
            self.xml.extend_from_slice(name.as_bytes());
            self.xml.push(b'>');
        }
    }

    /// An attribute of the element just started.
    pub(crate) fn attribute(
        &mut self,
        name: &str,
        value: &(impl AttributeValue + ?Sized),
    ) -> Result<()> {
        debug_assert!(self.in_tag, "an attribute follows its start tag");
        self.xml.push(b' ');
        self.xml.extend_from_slice(name.as_bytes());
        self.xml.extend_from_slice(b"=\"");
        value.push(&mut self.xml, self.number_text)?;
        self.xml.push(b'"');
        Ok(())
    }

    /// Character data.
    pub(crate) fn text(&mut self, text: &str) {
        self.close_tag();
        push_escaped(&mut self.xml, text);
    }

    /// Whole elements written before.
    pub(crate) fn raw(&mut self, elements: &[u8]) {
        self.close_tag();
        self.xml.extend_from_slice(elements);
    }

    fn close_tag(&mut self) {
        if self.in_tag {
            self.xml.push(b'>');
            self.in_tag = false;
        }
    }
}

/// What an attribute can hold.
pub(crate) trait AttributeValue {
    /// Appends the value as the format spells it.
    fn push(&self, xml: &mut Vec<u8>, number_text: NumberText) -> Result<()>;
}

impl AttributeValue for bool {
    fn push(&self, xml: &mut Vec<u8>, _number_text: NumberText) -> Result<()> {
        xml.push(if *self { b'1' } else { b'0' });
        Ok(())
    }
}

impl AttributeValue for u32 {
    fn push(&self, xml: &mut Vec<u8>, _number_text: NumberText) -> Result<()> {
        push_whole(xml, u64::from(*self));
        Ok(())
    }
}

impl AttributeValue for f64 {
    fn push(&self, xml: &mut Vec<u8>, number_text: NumberText) -> Result<()> {
        push_number(xml, *self, number_text)
    }
}

impl AttributeValue for str {
    /// XML reads a raw line feed or tab in an attribute as a space, so each
    /// is written as a character reference.
    fn push(&self, xml: &mut Vec<u8>, _number_text: NumberText) -> Result<()> {
        let mut rest = self;
        while let Some(index) = rest.find(['\n', '\t']) {
            push_escaped(xml, &rest[..index]);
            let reference: &[u8] = match rest.as_bytes()[index] {
                b'\n' => b"&#10;",
                _ => b"&#9;",
            };
            xml.extend_from_slice(reference);
            rest = &rest[index + 1..];
        }
        push_escaped(xml, rest);
        Ok(())
    }
}

impl AttributeValue for String {
    fn push(&self, xml: &mut Vec<u8>, number_text: NumberText) -> Result<()> {
        self.as_str().push(xml, number_text)
    }
}
