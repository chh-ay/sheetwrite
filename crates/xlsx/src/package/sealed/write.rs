use std::io::Write;

use rustc_hash::FxHashMap;
use sheetwrite_document::{
    to_json, ContentId, Contents, SealedLink, SealedPart, SealedPiece, SealedTarget, SharedBytes,
};

use super::target_part;
use crate::error::{PackageFault, Result};
use crate::package::relationships::{Relationship, Target};
use crate::package::{PackageWriter, PartName};

/// The writer after a part, with what the part is called or how its owner refers to it.
pub(crate) type Written<W, T> = Result<(PackageWriter<W>, T)>;

/// The names in this file, by those in the piece.
type NewNames<'p> = FxHashMap<&'p str, String>;

impl<W: Write> PackageWriter<W> {
    /// Writes the parts of the piece, and gives the relationships for its owner, with the ids that
    /// they had. Another piece with equal parts gets its own: Excel throws a drawing away when two
    /// frames lead to the same chart.
    pub(crate) fn write_sealed(
        self,
        piece: &SealedPiece,
        contents: &Contents,
    ) -> Written<W, Vec<Relationship>> {
        let links = piece.links.as_slice();
        let graph = PartGraph::of(piece);
        let (package, names) = self.write_reached(graph.places_of(links), &graph, contents)?;

        let own = links.iter().map(|link| relationship_of(link, &names));
        Ok((package, own.collect::<Result<_>>()?))
    }

    /// Writes one part of a piece with all below it, and gives its name in this file.
    pub(crate) fn write_sealed_part(
        self,
        name: &str,
        piece: &SealedPiece,
        contents: &Contents,
    ) -> Written<W, String> {
        let graph = PartGraph::of(piece);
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
    ) -> Written<W, NewNames<'p>> {
        let mut names = NewNames::default();
        let mut new_parts = Vec::new();
        for place in graph.reached_from(start) {
            let part = &graph.parts[place];
            let own_name = part.name.as_str();
            if is_image(part) {
                let claim = |package: &mut Self| package.claim_free_name(own_name);
                let content_type = part.content_type.as_str();
                let (rest, name) = self.write_image(part.content, content_type, contents, claim)?;
                self = rest;
                names.insert(own_name, name);
                continue;
            }

            let claimed = self.claim_free_name(own_name);
            names.insert(own_name, claimed.as_str().to_owned());
            new_parts.push((claimed, part));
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
    ) -> Written<W, String> {
        if let Some(name) = self.contents.images.get(&id) {
            let known = name.clone();
            return Ok((self, known));
        }

        let claimed = claim(&mut self);
        let name = claimed.as_str().to_owned();
        let mut part = self.start_claimed(claimed, content_type)?;
        part.write(held(contents, id)?)?;
        let mut package = part.finish()?;

        package.contents.images.insert(id, name.clone());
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

fn relationship_of(link: &SealedLink, names: &NewNames<'_>) -> Result<Relationship> {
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

/// What the link leads to, if a link of another frame can lead there too. Links with the same id
/// are one link when this is the same.
pub(crate) fn shared_target(piece: &SealedPiece, link: &SealedLink) -> Option<ContentId> {
    let target = match target_part(link) {
        None => to_json(&link.target),
        Some(name) => {
            let mut parts = piece.parts.as_slice().iter();
            let part = parts.find(|part| part.name == *name)?;
            is_image(part).then(|| part.content.to_text())?
        }
    };
    Some(ContentId::of(
        format!("{} {target}", link.kind.as_str()).as_bytes(),
    ))
}

/// Which part leads to which, by their places in the list. Links can go round in a circle.
struct PartGraph<'p> {
    parts: &'p [SealedPart],
    places: FxHashMap<&'p str, usize>,
    targets: Vec<Vec<usize>>,
}

impl<'p> PartGraph<'p> {
    fn of(piece: &'p SealedPiece) -> Self {
        let parts = piece.parts.as_slice();
        let named = parts.iter().enumerate();
        let mut graph = Self {
            parts,
            places: named
                .map(|(place, part)| (part.name.as_str(), place))
                .collect(),
            targets: Vec::new(),
        };

        let links = parts.iter().map(|part| part.links.as_slice());
        graph.targets = links.map(|of_part| graph.places_of(of_part)).collect();
        graph
    }

    /// The parts that these links name, each once.
    fn places_of(&self, links: &[SealedLink]) -> Vec<usize> {
        let targets = links.iter().filter_map(target_part);
        let mut places: Vec<_> = targets
            .filter_map(|name| self.places.get(name.as_str()).copied())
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
}
