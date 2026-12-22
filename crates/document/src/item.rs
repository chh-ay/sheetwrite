use crate::record::{write_string, Input, Record};

const ID_UNITS_MAX: usize = 128;

/// The id of a note, a link or another item, in files and between peers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ItemId(Box<str>);

impl ItemId {
    /// `None` for an id that is empty, too long, has white space at an end or
    /// holds a control character.
    #[must_use]
    pub fn new(id: &str) -> Option<Self> {
        let is_valid = !id.is_empty()
            && id.trim() == id
            && !id.contains(char::is_control)
            && is_within(id, ID_UNITS_MAX);

        is_valid.then(|| Self(Box::from(id)))
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        &self.0
    }
}

/// Lengths count UTF-16 units, as JavaScript and Excel do.
pub(crate) fn is_within(text: &str, units_max: usize) -> bool {
    text.len() <= units_max || text.encode_utf16().count() <= units_max
}

impl Record for ItemId {
    fn read(input: &mut Input<'_, '_>) -> Self {
        Self::new(&input.string()).unwrap_or_else(|| {
            input.refuse();
            Self(Box::from("refused"))
        })
    }

    fn write(&self, out: &mut String) {
        write_string(out, self.as_str());
    }
}

pub trait Item: Record + Clone + PartialEq {
    fn id(&self) -> &ItemId;
}

/// The items of one kind on a sheet, in the order of their ids, so that every
/// peer has them in the same order.
#[derive(Clone, Debug)]
pub struct Items<T> {
    list: Vec<T>,
}

impl<T> Default for Items<T> {
    fn default() -> Self {
        Self { list: Vec::new() }
    }
}

impl<T: Item> Items<T> {
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        &self.list
    }

    #[must_use]
    pub fn get(&self, id: &ItemId) -> Option<&T> {
        self.position(id)
            .ok()
            .and_then(|position| self.list.get(position))
    }

    /// Returns the item that had this id before.
    pub fn put(&mut self, item: T) -> Option<T> {
        match self.position(item.id()) {
            Ok(position) => self
                .list
                .get_mut(position)
                .map(|kept| std::mem::replace(kept, item)),
            Err(position) => {
                self.list.insert(position, item);
                None
            }
        }
    }

    pub fn remove(&mut self, id: &ItemId) -> Option<T> {
        self.position(id)
            .ok()
            .map(|position| self.list.remove(position))
    }

    fn position(&self, id: &ItemId) -> Result<usize, usize> {
        self.list.binary_search_by(|item| item.id().cmp(id))
    }
}

#[cfg(test)]
mod tests;
