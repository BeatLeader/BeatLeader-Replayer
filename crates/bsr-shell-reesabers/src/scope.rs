use crate::link::Link;
use crate::tables::{Category, CATEGORIES};

/// The settings tabs the ReeSabers setup shows in, each with its own categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Sabers,
    Notes,
}

impl Scope {
    pub const ALL: [Scope; 2] = [Scope::Sabers, Scope::Notes];

    /// The settings tab's id.
    pub fn tab(self) -> &'static str {
        match self {
            Scope::Sabers => "sabers",
            Scope::Notes => "notes",
        }
    }

    fn ids(self) -> &'static [&'static str] {
        match self {
            Scope::Sabers => &["sabers", "platform", "headset"],
            Scope::Notes => &["notes", "bombs"],
        }
    }

    pub fn categories(self) -> impl Iterator<Item = &'static Category> {
        CATEGORIES
            .iter()
            .filter(move |category| category.shown && self.ids().contains(&category.id))
    }

    pub fn lists(self) -> impl Iterator<Item = &'static str> {
        self.categories()
            .flat_map(|category| category.lists.iter().copied())
    }

    pub fn has_list(self, key: &str) -> bool {
        self.lists().any(|list| list == key)
    }

    /// The presets portal's parts bits.
    pub fn parts(self) -> u32 {
        self.categories()
            .fold(0, |parts, category| parts | category.part)
    }

    pub fn noun(self) -> &'static str {
        match self {
            Scope::Sabers => "saber",
            Scope::Notes => "note",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Scope::Sabers => "sabers",
            Scope::Notes => "notes",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// A link opens the scope's ReeSabers sub-tab: its source, or its setup with lists in the scope (with none in any,
    /// the first scope); so does the replay player's setup drawing in it (`drawn`: the lists the module draws from it).
    pub fn auto_open(self, link: Option<&Link>, drawn: &[&str]) -> bool {
        let linked = match link {
            Some(Link::Source { .. }) => true,
            Some(Link::Setup { setup, .. }) => {
                let named = |scope: Scope| scope.lists().any(|key| !setup.list(key).is_empty());
                if Scope::ALL.into_iter().any(named) {
                    named(self)
                } else {
                    self == Scope::ALL[0]
                }
            }
            _ => false,
        };
        linked || drawn.iter().any(|list| self.has_list(list))
    }
}
