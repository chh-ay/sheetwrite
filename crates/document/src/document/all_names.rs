use super::Document;
use crate::objects::SavedNames;
use crate::tabs::Tabs;

/// All that formulas can call by a name, at one moment. Copies share their lists.
#[derive(Clone, Debug, Default)]
pub struct AllNames {
    pub tables_and_names: SavedNames,
    pub tabs: Tabs,
}

impl AllNames {
    /// Whether nothing has changed in between. Equal names can also be made anew.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self.tables_and_names.is_same_list(&other.tables_and_names) && self.tabs == other.tabs
    }
}

impl Document {
    #[must_use]
    pub fn all_names(&self) -> AllNames {
        AllNames {
            tables_and_names: self.objects.saved_names(),
            tabs: self.tabs.clone(),
        }
    }
}
