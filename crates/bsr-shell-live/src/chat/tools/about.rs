//! The about box's editor (PROTOCOL 2.9): its text and links.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{is_js_whitespace, js_trim};

use crate::js::present;

pub const MAX_ABOUT_LINKS: usize = 10;

/// The links as saved: blank rows dropped, the rest trimmed; None when one lacks a title or an http(s) address.
pub fn about_links(rows: &[(String, String)]) -> Option<Vec<(String, String)>> {
    let links: Vec<(String, String)> = rows
        .iter()
        .filter(|(title, url)| !js_trim(title).is_empty() || !js_trim(url).is_empty())
        .map(|(title, url)| (js_trim(title).to_owned(), js_trim(url).to_owned()))
        .collect();
    let address_ok = |url: &str| {
        let lower = url.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("https://")
            .or_else(|| lower.strip_prefix("http://"));
        rest.is_some_and(|rest| !rest.is_empty() && !rest.chars().any(is_js_whitespace))
    };
    links
        .iter()
        .all(|(title, url)| !title.is_empty() && address_ok(url))
        .then_some(links)
}

/// The editor as it opens: the text and the links' (title, address).
pub fn about_form(about: Option<&Json>) -> (String, Vec<(String, String)>) {
    let text = |value: &Json, key: &str| {
        present(Some(value), key).map_or_else(String::new, Json::to_js_string)
    };
    let about = about.filter(|about| about.truthy());
    (
        about.map_or_else(String::new, |about| text(about, "description")),
        present(about, "links")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|link| (text(link, "title"), text(link, "url")))
            .collect(),
    )
}

/// setAbout's fields, or what is wrong with the links.
pub fn about_fields(
    description: &str,
    rows: &[(String, String)],
) -> Result<Vec<(String, Json)>, &'static str> {
    let links = about_links(rows).ok_or("Each link needs a title and an http(s) address.")?;
    let links = links.into_iter().map(|(title, url)| {
        Json::Obj(vec![
            ("title".into(), Json::Str(title)),
            ("url".into(), Json::Str(url)),
        ])
    });
    Ok(vec![
        ("description".into(), Json::str(description)),
        ("links".into(), Json::Arr(links.collect())),
    ])
}

#[cfg(test)]
mod tests {
    use super::about_links;

    fn rows(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(title, url)| ((*title).to_owned(), (*url).to_owned()))
            .collect()
    }

    #[test]
    fn about_links_as_saved() {
        assert_eq!(
            about_links(&rows(&[
                (" Discord ", " https://discord.gg/x "),
                ("", " "),
                ("Site", "HTTP://a.b")
            ])),
            Some(rows(&[
                ("Discord", "https://discord.gg/x"),
                ("Site", "HTTP://a.b")
            ]))
        );
        assert_eq!(about_links(&rows(&[("", "https://a.b")])), None);
        assert_eq!(about_links(&rows(&[("A", "ftp://a.b")])), None);
        assert_eq!(about_links(&rows(&[("A", "https://")])), None);
        assert_eq!(about_links(&rows(&[("A", "https://a b")])), None);
        assert_eq!(about_links(&[]), Some(Vec::new()));
    }
}
