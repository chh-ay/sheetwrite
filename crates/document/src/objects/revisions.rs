/// How often anything has changed when a list changed last. Whoever keeps what it has read
/// from a list compares the number, and nobody has to tell it.
#[derive(Clone, Debug)]
pub(crate) struct Revisions<K> {
    last: u64,
    /// In the order of the lists. One that is empty again keeps its number.
    of_lists: Vec<(K, u64)>,
}

impl<K> Default for Revisions<K> {
    fn default() -> Self {
        Self {
            last: 0,
            of_lists: Vec::new(),
        }
    }
}

impl<K: Ord + Clone> Revisions<K> {
    /// 0 for a list that never changed.
    pub(crate) fn of(&self, list: &K) -> u64 {
        self.place(list).map_or(0, |place| self.of_lists[place].1)
    }

    /// The highest number of the lists that are chosen.
    pub(crate) fn latest(&self, is_chosen: impl Fn(&K) -> bool) -> u64 {
        let chosen = self.of_lists.iter().filter(|(list, _)| is_chosen(list));
        chosen.map(|(_, revision)| *revision).max().unwrap_or(0)
    }

    /// Also for a change that is taken back: the number never goes down.
    pub(crate) fn raise(&mut self, list: &K) {
        self.last += 1;
        match self.place(list) {
            Ok(place) => self.of_lists[place].1 = self.last,
            Err(place) => self.of_lists.insert(place, (list.clone(), self.last)),
        }
    }

    fn place(&self, list: &K) -> Result<usize, usize> {
        self.of_lists.binary_search_by(|(other, _)| other.cmp(list))
    }
}
