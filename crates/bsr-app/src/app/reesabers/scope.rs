//! The settings tabs the ReeSabers setup shows in, each with its own categories.

use bsr_shell_reesabers::{self as rs, Category};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Sabers,
    Notes,
}

impl Scope {
    pub const ALL: [Scope; 2] = [Scope::Sabers, Scope::Notes];

    fn ids(self) -> &'static [&'static str] {
        match self {
            Scope::Sabers => &["sabers", "platform", "headset"],
            Scope::Notes => &["notes", "bombs"],
        }
    }

    pub fn categories(self) -> impl Iterator<Item = &'static Category> {
        rs::CATEGORIES
            .iter()
            .filter(move |c| c.shown && self.ids().contains(&c.id))
    }

    pub fn lists(self) -> impl Iterator<Item = &'static str> {
        self.categories().flat_map(|c| c.lists.iter().copied())
    }

    pub fn has_list(self, key: &str) -> bool {
        self.lists().any(|k| k == key)
    }

    /// The presets portal's parts bits.
    pub fn parts(self) -> u32 {
        self.categories().fold(0, |m, c| m | c.part)
    }

    pub fn one(self) -> &'static str {
        match self {
            Scope::Sabers => "saber",
            Scope::Notes => "note",
        }
    }

    pub fn many(self) -> &'static str {
        match self {
            Scope::Sabers => "sabers",
            Scope::Notes => "notes",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_split_the_shown_categories() {
        let ids = |s: Scope| s.categories().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(Scope::Sabers), ["sabers", "platform", "headset"]);
        assert_eq!(ids(Scope::Notes), ["notes", "bombs"]);
        let shown = rs::CATEGORIES.iter().filter(|c| c.shown).count();
        assert_eq!(ids(Scope::Sabers).len() + ids(Scope::Notes).len(), shown);
        assert_eq!(Scope::Notes.parts(), 2 | 4);
        assert!(Scope::Sabers.has_list("platform") && !Scope::Sabers.has_list("bombs"));
    }
}
