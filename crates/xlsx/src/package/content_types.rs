use rustc_hash::FxHashMap;

use super::CONTENT_TYPES_NAMESPACE;
use crate::error::{PackageFault, Result, XmlFault};
use crate::input::Input;
use crate::part_name::decode_part_name;
use crate::xml::reader::{Token, XmlReader};
use crate::xml::tag::StartTag;

/// What `[Content_Types].xml` says about the parts, by names in lower case.
#[derive(Debug, Default)]
pub(super) struct ContentTypes {
    by_part: FxHashMap<String, String>,
    by_extension: FxHashMap<String, String>,
}

impl ContentTypes {
    pub(super) fn read(mut xml: XmlReader<impl Input>) -> Result<Self> {
        let Token::Start(root) = xml.next_token()? else {
            return Err(xml.locate(XmlFault::Syntax));
        };
        let namespace = root.declared_namespace();
        if !namespace.is_some_and(|written| written.decode() == CONTENT_TYPES_NAMESPACE) {
            return Err(xml.locate(PackageFault::Root));
        }

        let mut types = Self::default();
        loop {
            match xml.next_token()? {
                Token::Start(tag) => types.add(tag),
                Token::Finish => return Ok(types),
                Token::End | Token::Text(_) => {}
            }
        }
    }

    /// An entry that names no part a package can have says nothing.
    fn add(&mut self, tag: StartTag<'_>) {
        let text = |name| tag.attribute(name).map(|value| value.decode());
        let Some(content_type) = text(b"ContentType".as_slice()) else {
            return;
        };

        if let Some(extension) = text(b"Extension") {
            self.by_extension
                .insert(extension.to_ascii_lowercase(), content_type.into_owned());
            return;
        }

        let part = text(b"PartName").and_then(|written| {
            let encoded = written.strip_prefix('/').unwrap_or(&written);
            decode_part_name(encoded.as_bytes()).ok()
        });
        if let Some(name) = part {
            self.by_part
                .insert(name.to_ascii_lowercase(), content_type.into_owned());
        }
    }

    pub(super) fn of(&self, part: &str) -> Option<&str> {
        let name = part.to_ascii_lowercase();
        let of_part = self.by_part.get(&name).or_else(|| {
            let (_, extension) = name.rsplit_once('.')?;
            self.by_extension.get(extension)
        });
        of_part.map(String::as_str)
    }
}
