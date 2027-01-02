use std::collections::HashSet;

use bsr_shell_core::settings::SettingsSearch;

use super::free_camera::POSE_ROWS;
use super::pane::tab_items;
use super::panes::{self, profile_cells, scheme_cells, ColourCell, Control, Item, Pane, Special};
use super::rows::{DISPLAY_HEADING, VSYNC_LABEL, VSYNC_TIP};
use super::special::VOLUME_ROWS;
use super::sub_tabs::{labels, scope_of};
use super::{tabs, Tab};

#[derive(Default)]
pub(in crate::ui) struct Hits {
    tabs: Vec<Tab>,
    whole: Vec<Tab>,
    items: HashSet<usize>,
    rows: HashSet<(usize, usize)>,
    display_rows: bool,
}

enum Texts {
    One(String),
    Rows(Vec<String>),
    None,
}

fn address(item: &Item) -> usize {
    std::ptr::from_ref(item) as usize
}

fn joined(parts: &[&str]) -> String {
    parts.join("\n")
}

fn cells_text(cells: &[ColourCell], search: &str) -> String {
    let mut parts = vec![search];
    for cell in cells {
        parts.extend([cell.label, cell.title, cell.key]);
    }
    joined(&parts)
}

fn texts(item: &Item) -> Texts {
    match item {
        Item::Row {
            label,
            tip,
            controls,
            ..
        } => {
            let mut parts = vec![*label, *tip];
            for control in controls {
                match control {
                    Control::Check(key) | Control::Color(key) | Control::Range { key, .. } => {
                        parts.push(key)
                    }
                    Control::Select { key, options } | Control::HighlightPaint { key, options } => {
                        parts.push(key);
                        parts.extend(options.iter().map(|option| option.1));
                    }
                    Control::JumpDistance => {}
                }
            }
            Texts::One(joined(&parts))
        }
        Item::Special { special, search } => match special {
            Special::AudioVolume => Texts::Rows(
                VOLUME_ROWS
                    .iter()
                    .map(|(key, label, title)| joined(&[label, title, key]))
                    .collect(),
            ),
            Special::FreeCameraPose => Texts::Rows(
                POSE_ROWS
                    .iter()
                    .map(|row| joined(&[row.label, row.title]))
                    .collect(),
            ),
            Special::ColorsScheme => Texts::One(cells_text(scheme_cells(), search)),
            Special::ColorsProfile => Texts::One(cells_text(profile_cells(), search)),
            Special::CustomModel { text, .. } => Texts::One(joined(&[search, text])),
            _ => Texts::One((*search).to_owned()),
        },
        Item::Header { .. } | Item::Hint { .. } => Texts::None,
    }
}

impl Hits {
    pub(in crate::ui) fn find(query: &str) -> Option<Hits> {
        let search = SettingsSearch::new(query)?;
        let mut hits = Hits::default();
        for (tab, pane) in tabs() {
            if search.matches(pane.label) {
                hits.whole.push(tab);
                hits.tabs.push(tab);
                continue;
            }
            if matches!(tab, Tab::Files | Tab::Account | Tab::Rendering) {
                continue;
            }
            let lists = match scope_of(tab) {
                Some(scope) => {
                    let subs = labels(scope);
                    vec![
                        (tab_items(tab).unwrap_or_default(), subs[0]),
                        (panes::custom_items(tab), subs[2]),
                    ]
                }
                None => vec![(tab_items(tab).unwrap_or_default(), "")],
            };
            let mut found = false;
            for (items, sub) in lists {
                found |= hits.walk(&search, pane.label, sub, items);
            }
            if tab == Tab::Graphics
                && search.matches(&joined(&[
                    pane.label,
                    DISPLAY_HEADING,
                    VSYNC_LABEL,
                    VSYNC_TIP,
                ]))
            {
                hits.display_rows = true;
                found = true;
            }
            if found {
                hits.tabs.push(tab);
            }
        }
        Some(hits)
    }

    fn walk(
        &mut self,
        search: &SettingsSearch,
        tab: &str,
        sub: &str,
        items: &'static [Item],
    ) -> bool {
        let mut found = false;
        let mut heading: Option<(&'static Item, &str)> = None;
        let mut whole_section = false;
        for item in items {
            if let Item::Header { header: title, .. } = item {
                heading = Some((item, title));
                whole_section = search.matches(&joined(&[tab, sub, title]));
                if whole_section {
                    self.items.insert(address(item));
                    found = true;
                }
                continue;
            }
            let title = heading.map_or("", |(_, title)| title);
            let shown = match texts(item) {
                Texts::Rows(rows) => {
                    let mut any = false;
                    for (k, text) in rows.iter().enumerate() {
                        if whole_section || search.matches(&joined(&[tab, sub, title, text])) {
                            self.rows.insert((address(item), k));
                            any = true;
                        }
                    }
                    any
                }
                _ if whole_section => true,
                Texts::One(text) => search.matches(&joined(&[tab, sub, title, &text])),
                Texts::None => false,
            };
            if shown {
                self.items.insert(address(item));
                if let Some((heading, _)) = heading {
                    self.items.insert(address(heading));
                }
                found = true;
            }
        }
        found
    }

    pub(in crate::ui) fn has_tab(&self, tab: Tab) -> bool {
        self.tabs.contains(&tab)
    }

    pub(in crate::ui) fn first_tab(&self, among: &[(Tab, &Pane)]) -> Option<Tab> {
        among
            .iter()
            .map(|(tab, _)| *tab)
            .find(|tab| self.has_tab(*tab))
    }

    pub(super) fn filters(&self, tab: Tab) -> bool {
        !self.whole.contains(&tab)
    }

    pub(super) fn shows(&self, item: &Item) -> bool {
        self.items.contains(&address(item))
    }

    pub(super) fn shows_row(&self, item: &Item, k: usize) -> bool {
        self.rows.contains(&(address(item), k))
    }

    pub(super) fn display_rows(&self) -> bool {
        self.display_rows
    }
}

#[cfg(test)]
mod tests {
    use super::super::pane::tab_items;
    use super::super::panes::{Control, Item, Special};
    use super::super::Tab;
    use super::Hits;

    fn hits(query: &str) -> Hits {
        Hits::find(query).expect("a query")
    }

    fn row<'a>(tab: Tab, key: &str) -> &'a Item {
        tab_items(tab)
            .unwrap()
            .iter()
            .find(|item| match item {
                Item::Row { controls, .. } => controls.iter().any(|c| match c {
                    Control::Check(k) | Control::Color(k) => *k == key,
                    Control::Range { key: k, .. } | Control::Select { key: k, .. } => *k == key,
                    _ => false,
                }),
                _ => false,
            })
            .unwrap_or_else(|| panic!("no row {key}"))
    }

    fn special<'a>(tab: Tab, which: Special) -> &'a Item {
        tab_items(tab)
            .unwrap()
            .iter()
            .find(|item| matches!(item, Item::Special { special, .. } if *special == which))
            .unwrap()
    }

    fn header<'a>(tab: Tab, title: &str) -> &'a Item {
        tab_items(tab)
            .unwrap()
            .iter()
            .find(|item| matches!(item, Item::Header { header: t, .. } if *t == title))
            .unwrap()
    }

    #[test]
    fn a_blank_query_finds_nothing_to_filter() {
        assert!(Hits::find(" ").is_none());
    }

    #[test]
    fn rows_match_with_their_section_heading() {
        let found = hits("trail length");
        assert!(found.has_tab(Tab::Sabers));
        assert!(!found.has_tab(Tab::Graphics));
        assert!(found.filters(Tab::Sabers));
        let trails = tab_items(Tab::Sabers).unwrap();
        let length = trails
            .iter()
            .find(|i| {
                matches!(
                    i,
                    Item::Row {
                        label: "Trail length",
                        ..
                    }
                )
            })
            .unwrap();
        assert!(found.shows(length));
        let width = trails
            .iter()
            .find(|i| {
                matches!(
                    i,
                    Item::Row {
                        label: "Trail width",
                        ..
                    }
                )
            })
            .unwrap();
        assert!(!found.shows(width));
    }

    #[test]
    fn a_tab_label_shows_the_whole_tab() {
        let found = hits("audio");
        assert!(found.has_tab(Tab::Audio));
        assert!(!found.filters(Tab::Audio));
    }

    #[test]
    fn keys_and_special_rows_match() {
        let found = hits("fov");
        assert!(found.shows(row(Tab::Camera, "freeCameraFov")));
        assert!(found.shows(row(Tab::Camera, "fov")));
        let found = hits("y rotation");
        let pose = special(Tab::Camera, Special::FreeCameraPose);
        assert!(found.shows(pose));
        assert!(found.shows_row(pose, 4));
        assert!(!found.shows_row(pose, 3));
        let found = hits("music");
        let volume = special(Tab::Audio, Special::AudioVolume);
        assert!(found.shows_row(volume, 2));
        assert!(!found.shows_row(volume, 0));
        assert!(!found.shows_row(volume, 4));
    }

    #[test]
    fn a_section_heading_shows_its_section() {
        let found = hits("back camera");
        assert!(found.shows(header(Tab::Camera, "Back camera")));
        assert!(found.shows(row(Tab::Camera, "orthographicBackFrustum")));
        assert!(!found.shows(row(Tab::Camera, "orthographicTopFrustum")));
    }

    #[test]
    fn specials_match_their_search_words() {
        let found = hits("video offset");
        assert!(found.has_tab(Tab::Cinema));
        assert!(found.shows(special(Tab::Cinema, Special::CinemaOffset)));
        assert!(hits("vsync").display_rows());
    }

    #[test]
    fn no_tab_for_a_query_nothing_matches() {
        let found = hits("qqqzzz");
        assert!(!found.has_tab(Tab::Camera));
        assert!(!found.has_tab(Tab::Audio));
    }
}
