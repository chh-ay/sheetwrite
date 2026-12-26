//! Parts that go from one file to the next without anybody reading them: a chart that has
//! something unknown, a diagram, macros. No message names their targets, because a path can name a
//! person.

use std::io::{Read, Seek, Write};
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};
use sheetwrite_document::{
    to_json, ContentId, Contents, KeptAddress, Loss, ProblemCode, SealedLink, SealedLinks,
    SealedPart, SealedParts, SealedTarget, SharedBytes, ShortText,
};

use super::relationships::{Relationship, Target};
use super::{PackageReader, PackageWriter, PartName};
use crate::error::{Error, PackageFault, Result};
use crate::input::Input as _;
use crate::subjects::{TABLES, WORKSHEETS};

/// A file writer packs no more into one part.
const PART_BYTES_MAX: usize = 256 * 1024 * 1024;

const UNKNOWN_CONTENT: &str = "application/octet-stream";

#[derive(Debug)]
pub(crate) enum NotSealed {
    /// A part is missing or broken, or a link names something that no file can have.
    Damaged,
    /// It leads to cells or tables, which every save writes anew.
    LeadsToCells,
    TooLarge,
}

impl From<Error> for NotSealed {
    /// Only this content is lost, so what exactly is wrong with it helps nobody.
    fn from(_: Error) -> Self {
        Self::Damaged
    }
}

impl NotSealed {
    pub(crate) const fn loss(&self) -> Loss<'static> {
        let reason = match self {
            Self::Damaged => "Content of the file is damaged. It was left out.",
            Self::LeadsToCells => {
                "Content of the file refers to a sheet or a table in a way that can't be kept. It \
                 was left out."
            }
            Self::TooLarge => "Content of the file is too large to be kept. It was left out.",
        };
        (ProblemCode::ContentNotRead, reason)
    }
}

/// Takes parts out of one file. Each is read once, however many links lead to it.
pub(crate) struct Sealer<'c> {
    contents: &'c mut Contents,
    /// By names in lower case.
    taken: FxHashMap<String, SealedPart>,
}

impl<'c> Sealer<'c> {
    pub(crate) fn new(contents: &'c mut Contents) -> Self {
        Self {
            contents,
            taken: FxHashMap::default(),
        }
    }

    /// The links of one owner, with all parts that they lead to.
    pub(crate) fn seal<F: Read + Seek>(
        &mut self,
        package: &mut PackageReader<F>,
        links: &[Relationship],
    ) -> Result<(SealedLinks, SealedParts), NotSealed> {
        let mut reached = Reached::default();
        let own_links = reached.follow(package, links)?;

        let mut parts = Vec::new();
        while let Some(name) = reached.unread.pop() {
            let key = name.as_str().to_ascii_lowercase();
            let part = match self.taken.get(&key) {
                Some(known) => {
                    reached.add_links(&known.links);
                    known.clone()
                }
                None => {
                    let related = package.relationships(name.as_str())?;
                    let part = SealedPart {
                        links: reached.follow(package, &related)?,
                        content_type: content_type_of(package, name.as_str())?,
                        content: self.take(package, name.as_str())?,
                        name,
                    };
                    self.taken.insert(key, part.clone());
                    part
                }
            };
            parts.push(part);
        }

        let all = SealedParts::new(parts).ok_or(NotSealed::TooLarge)?;
        Ok((own_links, all))
    }

    fn take<F: Read + Seek>(
        &mut self,
        package: &mut PackageReader<F>,
        name: &str,
    ) -> Result<ContentId, NotSealed> {
        let bytes = package.shared_bytes(name)?;
        self.contents
            .add(bytes)
            .map_err(|_refusal| NotSealed::TooLarge)
    }
}

fn content_type_of<F: Read + Seek>(
    package: &mut PackageReader<F>,
    name: &str,
) -> Result<ShortText, NotSealed> {
    let written = package.content_type(name)?;
    let text = ShortText::new(written.as_deref().unwrap_or(UNKNOWN_CONTENT));
    text.ok_or_else(|| Error::from(PackageFault::Relationship).into())
}

#[derive(Default)]
struct Reached {
    /// In lower case.
    names: FxHashSet<String>,
    unread: Vec<ShortText>,
}

impl Reached {
    fn follow<F: Read + Seek>(
        &mut self,
        package: &PackageReader<F>,
        related: &[Relationship],
    ) -> Result<SealedLinks, NotSealed> {
        let links = related
            .iter()
            .map(|relationship| sealed_link(package, relationship))
            .collect::<Result<Vec<_>, _>>()?;
        let sealed = SealedLinks::new(links).ok_or(NotSealed::TooLarge)?;

        self.add_links(&sealed);
        Ok(sealed)
    }

    fn add_links(&mut self, links: &SealedLinks) {
        for link in links.as_slice() {
            if let SealedTarget::Part(name) = &link.target {
                if self.names.insert(name.as_str().to_ascii_lowercase()) {
                    self.unread.push(name.clone());
                }
            }
        }
    }
}

fn sealed_link<F: Read + Seek>(
    package: &PackageReader<F>,
    relationship: &Relationship,
) -> Result<SealedLink, NotSealed> {
    let unusable = || NotSealed::from(Error::from(PackageFault::Relationship));
    let target = match &relationship.target {
        Target::Part(written) => {
            let name = package
                .own_name(written)
                .ok_or_else(|| Error::from(PackageFault::MissingPart))?;
            if is_written_anew(name) {
                return Err(NotSealed::LeadsToCells);
            }
            ShortText::new(name).map(SealedTarget::Part)
        }
        Target::Location(place) => KeptAddress::new(place).map(SealedTarget::Place),
        Target::External(address) => KeptAddress::new(address).map(SealedTarget::Outside),
        Target::Unusable(_) => None,
    };

    Ok(SealedLink {
        id: ShortText::new(&relationship.id).ok_or_else(unusable)?,
        kind: ShortText::new(&relationship.kind).ok_or_else(unusable)?,
        target: target.ok_or_else(unusable)?,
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
        let unread = Rc::get_mut(&mut bytes).expect("nobody else has the new bytes yet");
        let mut read_end = 0;
        while read_end < size {
            read_end += part.read(&mut unread[read_end..])?;
        }

        // The checksum is compared at the end.
        part.read(&mut [0])?;
        Ok(bytes)
    }
}

/// What the file has of the sealed parts and images so far.
#[derive(Default)]
pub(super) struct WrittenParts {
    /// By what the part and all parts below it are.
    sealed: FxHashMap<ContentId, String>,
    images: FxHashMap<ContentId, String>,
}

impl<W: Write> PackageWriter<W> {
    /// Writes the parts that the file doesn't have yet, and gives the relationships for their
    /// owner, with the ids that they had.
    pub(crate) fn write_sealed(
        self,
        links: &[SealedLink],
        parts: &[SealedPart],
        contents: &Contents,
    ) -> Result<(Self, Vec<Relationship>)> {
        let graph = PartGraph::of(parts);
        let (package, names) = self.write_reached(graph.places_of(links), &graph, contents)?;

        let own = links.iter().map(|link| relationship_of(link, &names));
        Ok((package, own.collect::<Result<_>>()?))
    }

    /// Writes one part of a piece with all below it, and gives its name in this file.
    pub(crate) fn write_sealed_part(
        self,
        name: &str,
        parts: &[SealedPart],
        contents: &Contents,
    ) -> Result<(Self, String)> {
        let graph = PartGraph::of(parts);
        let place = graph.places.get(name).ok_or(PackageFault::MissingPart)?;
        let (package, mut names) = self.write_reached(vec![*place], &graph, contents)?;
        let written = names.remove(name).ok_or(PackageFault::MissingPart)?;
        Ok((package, written))
    }

    fn write_reached<'p>(
        mut self,
        start: Vec<usize>,
        graph: &PartGraph<'p>,
        contents: &Contents,
    ) -> Result<(Self, FxHashMap<&'p str, String>)> {
        let mut names = FxHashMap::default();
        let mut new_parts = Vec::new();
        for place in graph.reached_from(start) {
            let part = &graph.parts[place];
            let own_name = part.name.as_str();
            let name = if is_image(part) {
                let claim = |package: &mut Self| package.claim_free_name(own_name);
                let content_type = part.content_type.as_str();
                let (rest, name) = self.write_image(part.content, content_type, contents, claim)?;
                self = rest;
                name
            } else {
                let identity = graph.identity(place);
                match self.contents.written.sealed.get(&identity) {
                    Some(name) => name.clone(),
                    None => {
                        let claimed = self.claim_free_name(own_name);
                        let name = claimed.as_str().to_owned();
                        let written = &mut self.contents.written;
                        written.sealed.insert(identity, name.clone());
                        new_parts.push((claimed, part));
                        name
                    }
                }
            };
            names.insert(own_name, name);
        }

        for (name, part) in new_parts {
            let mut new_part = self.start_claimed(name, part.content_type.as_str())?;
            for link in part.links.as_slice() {
                new_part.relate_with_id(relationship_of(link, &names)?)?;
            }
            new_part.write(held(contents, part.content)?)?;
            self = new_part.finish()?;
        }

        Ok((self, names))
    }

    /// Images are recognized by their bytes alone: a picture of the workbook and a kept shape can
    /// show the same one.
    pub(crate) fn write_image(
        mut self,
        id: ContentId,
        content_type: &str,
        contents: &Contents,
        claim: impl FnOnce(&mut Self) -> PartName,
    ) -> Result<(Self, String)> {
        if let Some(name) = self.contents.written.images.get(&id) {
            let known = name.clone();
            return Ok((self, known));
        }

        let claimed = claim(&mut self);
        let name = claimed.as_str().to_owned();
        let mut part = self.start_claimed(claimed, content_type)?;
        part.write(held(contents, id)?)?;
        let mut package = part.finish()?;

        let written = &mut package.contents.written;
        written.images.insert(id, name.clone());
        Ok((package, name))
    }
}

fn is_image(part: &SealedPart) -> bool {
    part.links.as_slice().is_empty() && part.content_type.as_str().starts_with("image/")
}

fn held(contents: &Contents, id: ContentId) -> Result<&SharedBytes> {
    let bytes = contents.get(id);
    bytes.ok_or_else(|| PackageFault::MissingPart.into())
}

/// Which part leads to which, by their places in the list. Links can go round in a circle.
pub(crate) struct PartGraph<'p> {
    parts: &'p [SealedPart],
    places: FxHashMap<&'p str, usize>,
    targets: Vec<Vec<usize>>,
    /// Of each part without those below it.
    digests: Vec<ContentId>,
}

impl<'p> PartGraph<'p> {
    pub(crate) fn of(parts: &'p [SealedPart]) -> Self {
        let named = parts.iter().enumerate();
        let mut graph = Self {
            parts,
            places: named
                .map(|(place, part)| (part.name.as_str(), place))
                .collect(),
            targets: Vec::new(),
            digests: parts
                .iter()
                .map(|part| ContentId::of(to_json(part).as_bytes()))
                .collect(),
        };
        let links = parts.iter().map(|part| part.links.as_slice());
        graph.targets = links.map(|of_part| graph.places_of(of_part)).collect();
        graph
    }

    /// The parts that these links name, each once.
    fn places_of(&self, links: &[SealedLink]) -> Vec<usize> {
        let targets = links.iter().filter_map(target_part);
        let mut places: Vec<_> = targets
            .filter_map(|name| self.places.get(name).copied())
            .collect();
        places.sort_unstable();
        places.dedup();
        places
    }

    /// `start` and all below it, in the order of the list.
    fn reached_from(&self, start: Vec<usize>) -> Vec<usize> {
        let mut is_reached = vec![false; self.parts.len()];
        let mut unread = start;
        while let Some(place) = unread.pop() {
            if !std::mem::replace(&mut is_reached[place], true) {
                unread.extend(&self.targets[place]);
            }
        }

        (0..self.parts.len())
            .filter(|place| is_reached[*place])
            .collect()
    }

    /// Equal for parts with the same name that are the same with everything below them.
    fn identity(&self, place: usize) -> ContentId {
        let mut below = self.reached_from(vec![place]);
        below.sort_unstable_by_key(|other| &self.parts[*other].name);

        let mut text = self.parts[place].name.as_str().to_owned();
        text.extend(below.iter().map(|other| self.digests[*other].to_text()));
        ContentId::of(text.as_bytes())
    }

    /// What a link leads to, before any part has a name in the new file. Two links with the same
    /// id collide when this differs.
    pub(crate) fn target_identity(&self, link: &SealedLink) -> ContentId {
        let place = target_part(link).and_then(|name| self.places.get(name));
        let target = match place {
            Some(&found) => self.identity(found).to_text(),
            None => to_json(&link.target),
        };
        ContentId::of(format!("{} {target}", link.kind.as_str()).as_bytes())
    }
}

fn target_part(link: &SealedLink) -> Option<&str> {
    match &link.target {
        SealedTarget::Part(name) => Some(name.as_str()),
        SealedTarget::Place(_) | SealedTarget::Outside(_) => None,
    }
}

fn relationship_of(link: &SealedLink, names: &FxHashMap<&str, String>) -> Result<Relationship> {
    let target = match &link.target {
        SealedTarget::Part(name) => {
            let written = names.get(name.as_str());
            Target::Part(written.ok_or(PackageFault::MissingPart)?.clone())
        }
        SealedTarget::Place(place) => Target::Location(place.as_str().to_owned()),
        SealedTarget::Outside(address) => Target::External(address.as_str().to_owned()),
    };

    Ok(Relationship {
        id: link.id.as_str().to_owned(),
        kind: link.kind.as_str().to_owned(),
        target,
    })
}

#[cfg(test)]
mod tests;
