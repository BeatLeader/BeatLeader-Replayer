//! The About tab (PROTOCOL 2.9): plain text, its URLs linked, and the channel's links.

use bsr_shell_core::json::{js_text, Json};

use super::info_field;
use crate::chat::parts::{link_parts, LinkPart};
use crate::chat::{ChatModel, You};
use crate::js::{dom_text, present};

#[derive(Clone, Debug, PartialEq)]
pub struct AboutView {
    pub description: Vec<LinkPart>,
    /// "No description yet." instead.
    pub empty: bool,
    /// Title and address.
    pub links: Vec<(String, String)>,
    pub can_edit: bool,
}

pub fn about_view(model: &ChatModel) -> AboutView {
    let about = info_field(model, "about").filter(|about| about.truthy());
    let description = present(about, "description");
    AboutView {
        description: description.map_or_else(Vec::new, |description| {
            link_parts(&description.to_js_string())
        }),
        empty: description.is_none(),
        links: present(about, "links")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|link| (dom_text(link.get("title")), js_text(link.get("url"))))
            .collect(),
        can_edit: model.you.as_ref().is_some_and(You::can_edit_about),
    }
}
