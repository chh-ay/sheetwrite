//! Elements of the small parts as records: one declaration ([`record!`]) says
//! which attributes and children an element has, in the format's order, and
//! gives its reader and its writer, so the two cannot disagree.
//!
//! A record keeps what the file says: an attribute the file leaves out is
//! `None`, not its default, and a keyword stays text, so one this crate has no
//! rule for is written back as it was read. Attributes and children a
//! declaration does not name are not kept.
//!
//! These elements are read once per file, so the token loop is one function
//! over `dyn Fields` instead of one copy per record.

use crate::error::{FormatFault, Result};
use crate::io::Input;
use crate::number::{parse_index, parse_number};
use crate::schema::{MAIN_NAMESPACE, MAIN_NAMESPACES, RELATIONSHIPS};
use crate::xml::markup::{AttributeValue, Markup};
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::{declares_namespace, local_name};
use crate::xml::text::{decode_escapes, decode_text, push_utf8};

/// The qualified name every record uses for a relationship id, whatever
/// prefix the file gives the namespace.
const RELATIONSHIP_ID: &str = "r:id";

/// A value read from an attribute.
pub(crate) trait Scalar: AttributeValue + Sized {
    /// The value `text` spells; one that does not read is as if left out.
    fn parse(text: &str) -> Option<Self>;
}

impl Scalar for bool {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "1" | "true" | "on" => Some(true),
            "0" | "false" | "off" => Some(false),
            _ => None,
        }
    }
}

impl Scalar for u32 {
    fn parse(text: &str) -> Option<Self> {
        parse_index(text.as_bytes())
    }
}

impl Scalar for f64 {
    fn parse(text: &str) -> Option<Self> {
        parse_number(text.as_bytes())
    }
}

impl Scalar for String {
    fn parse(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
}

/// The attributes and children of an element being read.
pub(crate) trait Fields<I> {
    /// Takes the attribute `name`.
    fn attribute(&mut self, name: &str, value: &str);

    /// Reads the child `name`, whose start tag `xml` just gave, to its end;
    /// `false`, having read nothing, for a child the record does not keep.
    fn child(&mut self, name: &str, xml: &mut XmlReader<I>) -> Result<bool>;

    /// Where the element's own text goes, if it has any.
    fn text(&mut self) -> Option<&mut String>;
}

/// An element that is read and written whole.
pub(crate) trait Element: Sized {
    /// Reads the element whose start tag `xml` just gave, to its end.
    fn read<I: Input>(xml: &mut XmlReader<I>) -> Result<Self>;

    /// Writes the element as `name`.
    fn push(&self, name: &str, markup: &mut Markup) -> Result<()>;
}

/// The field of a record that holds a child element, or a list of them.
/// `inner` is the name of the items when a container element holds the list.
pub(crate) trait Children {
    /// Takes the child whose start tag `xml` just gave.
    fn read_child<I: Input>(&mut self, inner: Option<&str>, xml: &mut XmlReader<I>) -> Result<()>;

    /// Writes the children.
    fn push_children(&self, name: &str, inner: Option<&str>, markup: &mut Markup) -> Result<()>;
}

impl<T: Element> Children for Option<T> {
    /// The first element of a name counts, as in the readers' other rules.
    fn read_child<I: Input>(&mut self, _inner: Option<&str>, xml: &mut XmlReader<I>) -> Result<()> {
        if self.is_some() {
            return xml.skip_element();
        }
        *self = Some(T::read(xml)?);
        Ok(())
    }

    fn push_children(&self, name: &str, _inner: Option<&str>, markup: &mut Markup) -> Result<()> {
        match self {
            Some(element) => element.push(name, markup),
            None => Ok(()),
        }
    }
}

impl<T: Element> Children for Vec<T> {
    fn read_child<I: Input>(&mut self, inner: Option<&str>, xml: &mut XmlReader<I>) -> Result<()> {
        let Some(item) = inner else {
            self.push(T::read(xml)?);
            return Ok(());
        };
        let depth = xml.depth();
        loop {
            match xml.next()? {
                Token::Start { name } if local_name(xml.bytes(name)) == local(item).as_bytes() => {
                    self.push(T::read(xml)?);
                }
                Token::Start { .. } => xml.skip_element()?,
                Token::End if xml.depth() < depth => return Ok(()),
                Token::End | Token::Text(_) | Token::Literal(_) => {}
                Token::Finish => return Ok(()),
            }
        }
    }

    fn push_children(&self, name: &str, inner: Option<&str>, markup: &mut Markup) -> Result<()> {
        let Some(item) = inner else {
            return self
                .iter()
                .try_for_each(|element| element.push(name, markup));
        };
        if self.is_empty() {
            return Ok(());
        }
        markup.start(name);
        markup.attribute("count", &crate::convert::u32_from_usize(self.len()))?;
        for element in self {
            element.push(item, markup)?;
        }
        markup.end(name);
        Ok(())
    }
}

/// An element that holds text and no attributes.
impl Element for String {
    fn read<I: Input>(xml: &mut XmlReader<I>) -> Result<Self> {
        let mut fields = TextFields(Self::new());
        read_fields(&mut fields, xml)?;
        Ok(fields.0)
    }

    fn push(&self, name: &str, markup: &mut Markup) -> Result<()> {
        markup.start(name);
        push_text(self, markup)?;
        markup.end(name);
        Ok(())
    }
}

/// Writes the text of the element just started; edge white space needs `xml:space`.
pub(crate) fn push_text(text: &str, markup: &mut Markup) -> Result<()> {
    if text.trim_matches([' ', '\t', '\n', '\r']).len() != text.len() {
        markup.attribute("xml:space", "preserve")?;
    }
    if !text.is_empty() {
        markup.text(text);
    }
    Ok(())
}

struct TextFields(String);

impl<I> Fields<I> for TextFields {
    fn attribute(&mut self, _name: &str, _value: &str) {}

    fn child(&mut self, _name: &str, _xml: &mut XmlReader<I>) -> Result<bool> {
        Ok(false)
    }

    fn text(&mut self) -> Option<&mut String> {
        Some(&mut self.0)
    }
}

/// An element whose one attribute `val` is its value, such as `<b/>` or
/// `<sz val="11"/>`; `None` when the file leaves the value to its default.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Valued<T>(pub Option<T>);

impl Valued<bool> {
    /// Whether the element switches its property on: `<b/>` does, `<b val="0"/>` does not.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.0 != Some(false)
    }
}

impl<T: Scalar> Element for Valued<T> {
    fn read<I: Input>(xml: &mut XmlReader<I>) -> Result<Self> {
        let mut fields = Self(None);
        read_fields(&mut fields, xml)?;
        Ok(fields)
    }

    fn push(&self, name: &str, markup: &mut Markup) -> Result<()> {
        markup.start(name);
        if let Some(value) = &self.0 {
            markup.attribute("val", value)?;
        }
        markup.end(name);
        Ok(())
    }
}

impl<I, T: Scalar> Fields<I> for Valued<T> {
    fn attribute(&mut self, name: &str, value: &str) {
        if name == "val" {
            self.0 = T::parse(value);
        }
    }

    fn child(&mut self, _name: &str, _xml: &mut XmlReader<I>) -> Result<bool> {
        Ok(false)
    }

    fn text(&mut self) -> Option<&mut String> {
        None
    }
}

/// An element this crate keeps as the file wrote it, start tag to end tag.
/// Its prefixes are those the part's root declares, which [`Namespaces`] keeps.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawElement(pub Vec<u8>);

impl Element for RawElement {
    fn read<I: Input>(xml: &mut XmlReader<I>) -> Result<Self> {
        xml.keep_element().map(Self)
    }

    fn push(&self, _name: &str, markup: &mut Markup) -> Result<()> {
        markup.raw(&self.0);
        Ok(())
    }
}

/// The prefixes a part's root element declares, and which of them a reader
/// that does not know them may ignore. The part written declares them again.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Namespaces(Vec<(String, String)>);

impl Namespaces {
    /// Reads the attributes of the start tag `xml` just gave.
    pub(crate) fn read<I: Input>(xml: &XmlReader<I>) -> Result<Self> {
        let mut declared = Vec::new();
        for attribute in xml.attributes() {
            let name = attribute.name;
            let prefix = name.strip_prefix(b"xmlns:");
            // The relationships prefix is the writer's own.
            let kept = prefix.is_some_and(|prefix_name| prefix_name != b"r")
                || (prefix.is_none() && name != b"Ignorable" && local_name(name) == b"Ignorable");
            if kept {
                declared.push((
                    String::from_utf8_lossy(name).into_owned(),
                    decoded(attribute.value)?,
                ));
            }
        }
        Ok(Self(declared))
    }

    /// Opens the root element `name` in the main namespace, with the
    /// relationships prefix `r` and every kept declaration.
    pub(crate) fn push_root(&self, name: &str, markup: &mut Markup) -> Result<()> {
        markup.start(name);
        markup.attribute("xmlns", MAIN_NAMESPACE)?;
        markup.attribute("xmlns:r", RELATIONSHIPS)?;
        self.0
            .iter()
            .try_for_each(|(declared, value)| markup.attribute(declared, value))
    }
}

/// Reads a part whose root element is `root` in the main namespace.
pub(crate) fn read_root<I: Input>(
    root: &str,
    target: &mut dyn Fields<I>,
    xml: &mut XmlReader<I>,
) -> Result<Namespaces> {
    loop {
        match xml.next()? {
            Token::Start { name } => {
                let qualified = xml.bytes(name);
                if local_name(qualified) != root.as_bytes()
                    || !declares_namespace(qualified, xml.attributes(), MAIN_NAMESPACES)
                {
                    return Err(FormatFault::Root.into());
                }
                let namespaces = Namespaces::read(xml)?;
                read_fields(target, xml)?;
                return Ok(namespaces);
            }
            Token::Text(_) | Token::Literal(_) | Token::End => {}
            Token::Finish => return Err(FormatFault::Root.into()),
        }
    }
}

/// Reads the attributes and content of the element whose start tag `xml`
/// just gave into `target`, to the element's end.
pub(crate) fn read_fields<I: Input>(
    target: &mut dyn Fields<I>,
    xml: &mut XmlReader<I>,
) -> Result<()> {
    for attribute in xml.attributes() {
        let qualified = attribute.name;
        let is_relationship = local_name(qualified) == b"id" && qualified != b"id";
        let value = decoded(attribute.value)?;
        if is_relationship {
            target.attribute(RELATIONSHIP_ID, &value);
        } else {
            target.attribute(&String::from_utf8_lossy(qualified), &value);
        }
    }
    let depth = xml.depth();
    loop {
        match xml.next()? {
            Token::Start { name } => {
                let element = String::from_utf8_lossy(local_name(xml.bytes(name))).into_owned();
                if !target.child(&element, xml)? {
                    xml.skip_element()?;
                }
            }
            Token::End if xml.depth() < depth => {
                if let Some(text) = target.text() {
                    decode_escapes(text, 0);
                }
                return Ok(());
            }
            Token::Text(span) => {
                if let Some(text) = target.text() {
                    decode_text(xml.bytes(span), text)?;
                }
            }
            Token::Literal(span) => {
                if let Some(text) = target.text() {
                    push_utf8(xml.bytes(span), text)?;
                }
            }
            Token::End => {}
            Token::Finish => return Ok(()),
        }
    }
}

/// An attribute's text, with its references and escapes resolved.
fn decoded(raw: &[u8]) -> Result<String> {
    let mut text = String::new();
    decode_text(raw, &mut text)?;
    decode_escapes(&mut text, 0);
    Ok(text)
}

/// `name` without its prefix: elements are matched by local name.
pub(crate) const fn local(name: &str) -> &str {
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b':' {
            return name.split_at(index + 1).1;
        }
        index += 1;
    }
    name
}

/// Declares an element as a record, with its reader and its writer.
///
/// `attributes` are `field: type = "name"`, each an `Option` in the record;
/// `children` are `field: Option<_> or Vec<_> = "name"`, or
/// `= "container" > "item"` for a list inside its own element, in the order
/// the format gives them; `text` names the field of the element's own text.
macro_rules! record {
    (
        $(#[$record_attribute:meta])*
        $visibility:vis struct $record:ident {
            $(attributes { $(
                $(#[$attribute_doc:meta])*
                $attribute:ident: $attribute_type:ty = $attribute_name:literal,
            )* })?
            $(children { $(
                $(#[$child_doc:meta])*
                $child:ident: $child_type:ty = $child_name:literal $(> $item_name:literal)?,
            )* })?
            $(text { $(#[$text_doc:meta])* $text:ident })?
        }
    ) => {
        $(#[$record_attribute])*
        #[derive(Debug, Clone, Default)]
        $visibility struct $record {
            $($($(#[$attribute_doc])* pub $attribute: Option<$attribute_type>,)*)?
            $($($(#[$child_doc])* pub $child: $child_type,)*)?
            $($(#[$text_doc])* pub $text: String,)?
        }

        impl<I: $crate::io::Input> $crate::record::Fields<I> for $record {
            fn attribute(&mut self, name: &str, value: &str) {
                $($(if name == $attribute_name {
                    self.$attribute = $crate::record::Scalar::parse(value);
                    return;
                })*)?
                let _unkept = (name, value);
            }

            fn child(
                &mut self,
                name: &str,
                xml: &mut $crate::xml::reader::XmlReader<I>,
            ) -> $crate::error::Result<bool> {
                $($(if name == $crate::record::local($child_name) {
                    let item: Option<&str> = record!(@item $($item_name)?);
                    $crate::record::Children::read_child(&mut self.$child, item, xml)?;
                    return Ok(true);
                })*)?
                let _unkept = (name, xml);
                Ok(false)
            }

            fn text(&mut self) -> Option<&mut String> {
                record!(@text self $($text)?)
            }
        }

        impl $record {
            /// Writes the attributes and children into the element just started.
            pub(crate) fn push_fields(
                &self,
                markup: &mut $crate::xml::markup::Markup,
            ) -> $crate::error::Result<()> {
                $($(if let Some(value) = &self.$attribute {
                    markup.attribute($attribute_name, value)?;
                })*)?
                $($($crate::record::Children::push_children(
                    &self.$child,
                    $child_name,
                    record!(@item $($item_name)?),
                    markup,
                )?;)*)?
                $($crate::record::push_text(&self.$text, markup)?;)?
                Ok(())
            }
        }

        impl $crate::record::Element for $record {
            fn read<I: $crate::io::Input>(
                xml: &mut $crate::xml::reader::XmlReader<I>,
            ) -> $crate::error::Result<Self> {
                let mut record = Self::default();
                $crate::record::read_fields(&mut record, xml)?;
                Ok(record)
            }

            fn push(
                &self,
                name: &str,
                markup: &mut $crate::xml::markup::Markup,
            ) -> $crate::error::Result<()> {
                markup.start(name);
                self.push_fields(markup)?;
                markup.end(name);
                Ok(())
            }
        }
    };
    (@item) => { None };
    (@item $item_name:literal) => { Some($item_name) };
    (@text $record:ident) => { None };
    (@text $record:ident $text:ident) => { Some(&mut $record.$text) };
}
