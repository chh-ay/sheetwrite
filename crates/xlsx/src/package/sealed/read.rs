use std::io::{Read, Seek};
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::{
    Contents, KeptAddress, SealedLink, SealedLinks, SealedPart, SealedParts, SealedTarget,
    SharedBytes, ShortText,
};

use super::{target_part, NotSealed};
use crate::error::{Error, PackageFault, Result};
use crate::input::Input as _;
use crate::package::relationships::{Relationship, Target};
use crate::package::PackageReader;
use crate::subjects::{TABLES, WORKSHEETS};

/// Larger ones aren't kept.
const PART_BYTES_MAX: usize = 256 * 1024 * 1024;

const UNKNOWN_CONTENT: &str = "application/octet-stream";

/// The links of one owner, with all parts that they lead to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Below {
    pub(crate) links: SealedLinks,
    pub(crate) parts: SealedParts,
}

/// Takes parts out of one file. Each is read once, however many owners lead to it.
#[derive(Default)]
pub(crate) struct Sealer {
    /// By names in lower case.
    taken: FxHashMap<String, SealedPart>,
}

impl Sealer {
    pub(crate) fn seal<F: Read + Seek>(
        &mut self,
        package: &mut PackageReader<F>,
        links: &[Relationship],
        contents: &mut Contents,
    ) -> Result<Below, NotSealed> {
        let own_links = sealed_links(package, links)?;
        let mut reached = Reached::default();
        reached.add_targets(&own_links);

        let mut parts = Vec::new();
        while let Some(name) = reached.unread.pop() {
            let part = self.part(package, &name, contents)?;
            reached.add_targets(&part.links);
            parts.push(part);
        }

        Ok(Below {
            links: own_links,
            parts: SealedParts::new(parts).ok_or(NotSealed::TooLarge)?,
        })
    }

    fn part<F: Read + Seek>(
        &mut self,
        package: &mut PackageReader<F>,
        name: &ShortText,
        contents: &mut Contents,
    ) -> Result<SealedPart, NotSealed> {
        let key = name.as_str().to_ascii_lowercase();
        if let Some(known) = self.taken.get(&key) {
            return Ok(known.clone());
        }

        let related = package.relationships(name.as_str())?;
        let bytes = package.shared_bytes(name.as_str())?;
        let part = SealedPart {
            name: name.clone(),
            content_type: content_type_of(package, name.as_str())?,
            content: contents
                .add(bytes)
                .map_err(|_refusal| NotSealed::TooLarge)?,
            links: sealed_links(package, &related)?,
        };
        self.taken.insert(key, part.clone());
        Ok(part)
    }
}

/// Links can go round in a circle, so each part is noted when a link first leads to it.
#[derive(Default)]
struct Reached {
    /// In lower case.
    names: FxHashSet<String>,
    unread: Vec<ShortText>,
}

impl Reached {
    fn add_targets(&mut self, links: &SealedLinks) {
        for name in links.as_slice().iter().filter_map(target_part) {
            if self.names.insert(name.as_str().to_ascii_lowercase()) {
                self.unread.push(name.clone());
            }
        }
    }
}

fn content_type_of<F: Read + Seek>(
    package: &mut PackageReader<F>,
    name: &str,
) -> Result<ShortText, NotSealed> {
    let written = package.content_type(name)?;
    ShortText::new(written.as_deref().unwrap_or(UNKNOWN_CONTENT)).ok_or(NotSealed::Damaged)
}

fn sealed_links<F: Read + Seek>(
    package: &PackageReader<F>,
    related: &[Relationship],
) -> Result<SealedLinks, NotSealed> {
    let links = related
        .iter()
        .map(|relationship| sealed_link(package, relationship))
        .collect::<Result<Vec<_>, _>>()?;
    SealedLinks::new(links).ok_or(NotSealed::TooLarge)
}

fn sealed_link<F: Read + Seek>(
    package: &PackageReader<F>,
    relationship: &Relationship,
) -> Result<SealedLink, NotSealed> {
    let target = match &relationship.target {
        Target::Part(written) => {
            let own_name = package.own_name(written);
            let name = own_name.ok_or_else(|| Error::from(PackageFault::MissingPart))?;
            if is_written_anew(name) {
                return Err(NotSealed::LeadsToCells);
            }
            ShortText::new(name).map(SealedTarget::Part)
        }
        Target::Location(place) => KeptAddress::new(place).map(SealedTarget::Place),
        Target::External(address) => KeptAddress::new(address).map(SealedTarget::Outside),
        Target::Unusable(_) => None,
    };

    let text = |written: &str| ShortText::new(written).ok_or(NotSealed::Damaged);
    Ok(SealedLink {
        id: text(&relationship.id)?,
        kind: text(&relationship.kind)?,
        target: target.ok_or(NotSealed::Damaged)?,
    })
}

/// A copy from the opened file would be out of date.
fn is_written_anew(part: &str) -> bool {
    const OF_WORKBOOK: [&str; 3] = ["xl/workbook.xml", "xl/styles.xml", "xl/sharedstrings.xml"];

    let name = part.to_ascii_lowercase();
    let mut folders = WORKSHEETS.parts.iter().chain(TABLES.parts);
    folders.any(|folder| name.starts_with(folder)) || OF_WORKBOOK.contains(&name.as_str())
}

impl<F: Read + Seek> PackageReader<F> {
    /// The whole part in the form that a workbook holds it, so that it is never there twice.
    pub(crate) fn shared_bytes(&mut self, name: &str) -> Result<SharedBytes, NotSealed> {
        let mut part = self.part(name)?;
        let size = part.inflated_bytes();
        if size > PART_BYTES_MAX {
            return Err(NotSealed::TooLarge);
        }

        let mut bytes: SharedBytes = std::iter::repeat_n(0, size).collect();
        let unread = Rc::make_mut(&mut bytes);
        let mut read_end = 0;
        while read_end < size {
            read_end += part.read(&mut unread[read_end..])?;
        }

        // The checksum is compared at the end.
        part.read(&mut [0])?;
        Ok(bytes)
    }
}
