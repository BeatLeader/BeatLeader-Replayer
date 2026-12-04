use std::sync::OnceLock;

use super::{attr, leak_unescape, text_after, INDEX_HTML};

pub(in crate::ui) struct ColourCell {
    pub(in crate::ui) key: &'static str,
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) title: &'static str,
    pub(in crate::ui) lights: bool,
}

fn colour_cells(start: usize, end: usize, open: &str) -> Vec<ColourCell> {
    let html = INDEX_HTML;
    let mut out = Vec::new();
    let mut at = start;
    while let Some(p) = html[at..end].find(open) {
        let s = at + p;
        let tag_end = html[s..end].find('>').map_or(end, |e| s + e + 1);
        let close = html[s..end].find("</label>").map_or(end, |e| s + e);
        let inner = &html[tag_end..close];
        let key = inner
            .find("<input")
            .and_then(|i| attr(&inner[i..], "id"))
            .unwrap_or("");
        let label = text_after(html, tag_end, "<span>").unwrap_or("");
        let lights = attr(&html[s..tag_end], "class")
            .is_some_and(|c| c.split(' ').any(|c| c == "lightsColor"));
        out.push(ColourCell {
            key,
            label: leak_unescape(label),
            title: leak_unescape(attr(&html[s..tag_end], "title").unwrap_or("")),
            lights,
        });
        at = close;
    }
    out
}

pub(in crate::ui) fn profile_cells() -> &'static [ColourCell] {
    static CELLS: OnceLock<Vec<ColourCell>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let html = INDEX_HTML;
        let Some(start) = html.find("<div id=\"profileColors\"") else {
            return Vec::new();
        };
        let end = html[start..]
            .find("id=\"profileColorsNote\"")
            .map_or(html.len(), |e| start + e);
        colour_cells(start, end, "<label class=\"schemeColor profileColor\"")
    })
}

pub(in crate::ui) fn scheme_cells() -> &'static [ColourCell] {
    static CELLS: OnceLock<Vec<ColourCell>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let html = INDEX_HTML;
        let Some(details) = html.find("<div id=\"colorOverrideDetails\"") else {
            return Vec::new();
        };
        let Some(g) = html[details..]
            .find("<div class=\"schemeGrid\"")
            .map(|g| details + g)
        else {
            return Vec::new();
        };
        let end = html[g..].find("</div>").map_or(html.len(), |e| g + e);
        colour_cells(g, end, "<label class=\"schemeColor")
    })
}
