//! The custom saber a player shared through TA (TournamentAssistantShared/Sabers/SaberFiles.cs): a TARF header's
//! `sabers` custom fields, or the `ta:saber` extension of a live stream's start packet. Either names the file by its
//! content guid and says where to download it: a full URL, or an endpoint the guid is appended to. A site that serves
//! recordings with sealed sabers adds `sabers_format` (`format` in the extension).

use std::collections::BTreeMap;

use bsr_shell_core::json::{self, Json};

const GUID_FIELD: &str = "sabers";
const URL_FIELD: &str = "sabers_url";
const ENDPOINT_FIELD: &str = "sabers_endpoint";
const FORMAT_FIELD: &str = "sabers_format";

const SEALED: &str = "sealed";

pub const LIVE_EXTENSION: &str = "ta:saber";

/// A larger extension is not a saber reference.
const MAX_EXTENSION: usize = 8 << 10;
const MAX_URL: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaberReference {
    /// Lowercase and dashed.
    pub guid: String,
    pub url: String,
    pub file_name: Option<String>,
    /// The URL describes a sealed saber rather than being a saber file (docs/custom_sabers.md).
    pub sealed: bool,
}

impl SaberReference {
    pub fn from_fields(fields: &BTreeMap<String, String>) -> Option<SaberReference> {
        let field = |key: &str| fields.get(key).map(String::as_str);
        resolve(
            field(GUID_FIELD)?,
            field(URL_FIELD),
            field(ENDPOINT_FIELD),
            None,
            field(FORMAT_FIELD),
        )
    }

    pub fn from_extension(payload: &[u8]) -> Option<SaberReference> {
        if payload.len() > MAX_EXTENSION {
            return None;
        }
        let value = json::parse(std::str::from_utf8(payload).ok()?).ok()?;
        let text = |key: &str| value.get(key).and_then(Json::as_str);
        resolve(
            text("guid")?,
            text("url"),
            text("endpoint"),
            text("fileName"),
            text("format"),
        )
    }

    /// The ref the custom saber settings take for it.
    pub fn source(&self) -> String {
        if self.sealed {
            format!("{SEALED}:{}", self.url)
        } else {
            self.url.clone()
        }
    }

    pub fn to_json(&self) -> String {
        let mut object = vec![
            ("guid".to_owned(), Json::str(&self.guid)),
            ("source".to_owned(), Json::str(&self.source())),
        ];
        if let Some(name) = &self.file_name {
            object.push(("fileName".to_owned(), Json::str(name)));
        }
        Json::Obj(object).stringify()
    }
}

/// The URL when it is one, else the endpoint followed by the guid; None when neither can be fetched or the format is
/// one this version doesn't know.
fn resolve(
    guid: &str,
    url: Option<&str>,
    endpoint: Option<&str>,
    file_name: Option<&str>,
    format: Option<&str>,
) -> Option<SaberReference> {
    let guid = normalize_guid(guid)?;
    let sealed = match format.map(str::trim).unwrap_or_default() {
        "" => false,
        SEALED => true,
        _ => return None,
    };

    let url = url
        .map(str::trim)
        .filter(|url| fetchable(url))
        .map(str::to_owned)
        .or_else(|| {
            let endpoint = endpoint.map(str::trim).filter(|e| fetchable(e))?;
            let separator = if endpoint.ends_with('/') { "" } else { "/" };
            Some(format!("{endpoint}{separator}{guid}"))
        })?;

    let file_name = file_name
        .map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name).trim())
        .filter(|name| !name.is_empty() && name.len() <= 200)
        .map(str::to_owned);

    Some(SaberReference {
        guid,
        url,
        file_name,
        sealed,
    })
}

fn fetchable(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let scheme = if lower.starts_with("https://") {
        8
    } else if lower.starts_with("http://") {
        7
    } else {
        return false;
    };
    url.len() <= MAX_URL
        && url.len() > scheme
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Any casing, with or without dashes or braces, as .NET's Guid.TryParse reads TA's guids; None when it isn't one.
fn normalize_guid(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .strip_prefix('{')
        .and_then(|t| t.strip_suffix('}'))
        .unwrap_or(text);
    let hex: String = match text.len() {
        32 => text.to_owned(),
        36 if [8, 13, 18, 23].iter().all(|&i| text.as_bytes()[i] == b'-') => text.replace('-', ""),
        _ => return None,
    };
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GUID: &str = "d1945aaa-1a84-88ff-b612-89092f0e0cc2";

    fn fields(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn url_wins_over_endpoint() {
        let reference = SaberReference::from_fields(&fields(&[
            ("sabers", GUID),
            ("sabers_url", "https://ta.example/api/sabers/other"),
            ("sabers_endpoint", "https://ta.example/api/sabers/"),
        ]))
        .unwrap();
        assert_eq!(reference.url, "https://ta.example/api/sabers/other");
        assert_eq!(reference.guid, GUID);
    }

    #[test]
    fn endpoint_takes_the_guid() {
        let with_slash = fields(&[
            ("sabers", GUID),
            ("sabers_endpoint", "https://ta.example/api/sabers/"),
        ]);
        let without = fields(&[
            ("sabers", GUID),
            ("sabers_endpoint", "https://ta.example/api/sabers"),
        ]);
        let expected = format!("https://ta.example/api/sabers/{GUID}");
        assert_eq!(
            SaberReference::from_fields(&with_slash).unwrap().url,
            expected
        );
        assert_eq!(SaberReference::from_fields(&without).unwrap().url, expected);
    }

    #[test]
    fn unusable_references() {
        let cases = [
            fields(&[]),
            fields(&[("sabers", GUID)]),
            fields(&[
                ("sabers", "not-a-guid"),
                ("sabers_endpoint", "https://ta.example/"),
            ]),
            fields(&[("sabers", GUID), ("sabers_url", "javascript:alert(1)")]),
            fields(&[("sabers", GUID), ("sabers_url", "https://")]),
            fields(&[("sabers", GUID), ("sabers_endpoint", "ftp://ta.example/")]),
        ];
        for case in cases {
            assert_eq!(SaberReference::from_fields(&case), None, "{case:?}");
        }
    }

    #[test]
    fn a_bad_url_falls_back_to_the_endpoint() {
        let reference = SaberReference::from_fields(&fields(&[
            ("sabers", GUID),
            ("sabers_url", "not a url"),
            ("sabers_endpoint", "http://localhost:8675/api/sabers/"),
        ]))
        .unwrap();
        assert_eq!(
            reference.url,
            format!("http://localhost:8675/api/sabers/{GUID}")
        );
    }

    #[test]
    fn the_format_says_whether_the_url_is_a_sealed_saber() {
        let of = |format: &str| {
            SaberReference::from_fields(&fields(&[
                ("sabers", GUID),
                ("sabers_url", "https://bk.example/sabers/1"),
                ("sabers_format", format),
            ]))
        };
        assert_eq!(of("").unwrap().source(), "https://bk.example/sabers/1");
        assert_eq!(
            of("sealed").unwrap().source(),
            "sealed:https://bk.example/sabers/1"
        );
        assert_eq!(of("something newer"), None);

        let live =
            format!(r#"{{"guid":"{GUID}","url":"https://bk.example/sabers/1","format":"sealed"}}"#);
        let live = SaberReference::from_extension(live.as_bytes()).unwrap();
        assert!(live.sealed);
        assert_eq!(
            live.to_json(),
            format!(r#"{{"guid":"{GUID}","source":"sealed:https://bk.example/sabers/1"}}"#)
        );
    }

    #[test]
    fn guid_forms() {
        let upper = "{D1945AAA-1A84-88FF-B612-89092F0E0CC2}";
        let bare = "d1945aaa1a8488ffb61289092f0e0cc2";
        assert_eq!(normalize_guid(upper).as_deref(), Some(GUID));
        assert_eq!(normalize_guid(bare).as_deref(), Some(GUID));
        assert_eq!(normalize_guid("d1945aaa-1a84-88ff-b612-89092f0e0cc"), None);
        assert_eq!(normalize_guid("../../etc/passwd"), None);
    }

    #[test]
    fn live_extension() {
        let payload = format!(
            r#"{{"guid":"{GUID}","fileName":"Sabers/EUC.saber","url":"https://ta.example/api/sabers/{GUID}","endpoint":"https://ta.example/api/sabers/"}}"#
        );
        let reference = SaberReference::from_extension(payload.as_bytes()).unwrap();
        assert_eq!(reference.file_name.as_deref(), Some("EUC.saber"));
        assert_eq!(
            reference.url,
            format!("https://ta.example/api/sabers/{GUID}")
        );

        assert_eq!(SaberReference::from_extension(b"not json"), None);
        assert_eq!(
            SaberReference::from_extension(b"{\"url\":\"https://ta.example/x\"}"),
            None
        );
        assert_eq!(SaberReference::from_extension(&[0xff, 0xfe]), None);
    }
}
