//! Local presets: a .reesaber or .json file picked on this device, or one a URL serves. They go in the viewer's own
//! setup under negative ids and never reach the profile or a link.

use bsr_format::zip::{crc32_update, read_zip_entry};
use bsr_shell_core::json::{js_text, Json};
use bsr_shell_core::web_url::WebUrl;

use crate::edit::{add_file, Added};
use crate::link::{Link, Source};
use crate::setup::Setup;
use crate::tables::{category_of_root, list_of, Category, MAX_GROUPS, ROOT_NAMES};
use crate::values::{is_local, is_object};

/// A local preset's largest file (the custom models' limit).
pub const MAX_LOCAL_BYTES: usize = 64 << 20;
const PRESET_JSON_LIMIT: usize = 16 << 20;
/// PresetArchive's ZipSignature.
const ZIP_SIGNATURE: &[u8] = b"PK\x03\x04";
/// RootType.Saber: PeekHeader's default.
const SABER: i32 = 0;

#[derive(Debug, PartialEq)]
enum Token {
    StartObject,
    EndObject,
    StartArray,
    EndArray,
    Name(String),
    /// None: past Int32 (Convert.ToInt32 throws).
    Integer(Option<i32>),
    /// A string, float, boolean or null.
    Primitive,
}

/// Newtonsoft's JsonTextReader as far as PeekHeader reads: an error is its exception.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    in_object: Vec<bool>,
}

impl Reader<'_> {
    fn skip_space(&mut self) -> Result<(), ()> {
        loop {
            match self.text.get(self.at) {
                Some(b' ' | b'\t' | b'\r' | b'\n' | b',') => self.at += 1,
                Some(b'/') => match self.text.get(self.at + 1) {
                    Some(b'/') => {
                        while self.text.get(self.at).is_some_and(|&b| b != b'\n') {
                            self.at += 1;
                        }
                    }
                    Some(b'*') => {
                        let end = self.text[self.at + 2..]
                            .windows(2)
                            .position(|w| w == b"*/")
                            .ok_or(())?;
                        self.at += 2 + end + 2;
                    }
                    _ => return Err(()),
                },
                _ => return Ok(()),
            }
        }
    }

    fn string(&mut self, quote: u8) -> Result<String, ()> {
        let mut out = Vec::new();
        self.at += 1;
        loop {
            let b = *self.text.get(self.at).ok_or(())?;
            self.at += 1;
            match b {
                b'\\' => {
                    let e = *self.text.get(self.at).ok_or(())?;
                    self.at += 1;
                    match e {
                        b'u' => {
                            let hex = self.text.get(self.at..self.at + 4).ok_or(())?;
                            let code =
                                u32::from_str_radix(std::str::from_utf8(hex).map_err(drop)?, 16)
                                    .map_err(drop)?;
                            self.at += 4;
                            let c = char::from_u32(code).unwrap_or('\u{fffd}');
                            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                        }
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        other => out.push(other),
                    }
                }
                b if b == quote => return Ok(String::from_utf8_lossy(&out).into_owned()),
                b => out.push(b),
            }
        }
    }

    fn next(&mut self) -> Result<Option<Token>, ()> {
        self.skip_space()?;
        let Some(&b) = self.text.get(self.at) else {
            return Ok(None);
        };
        let token = match b {
            b'{' | b'[' => {
                self.at += 1;
                self.in_object.push(b == b'{');
                if b == b'{' {
                    Token::StartObject
                } else {
                    Token::StartArray
                }
            }
            b'}' | b']' => {
                self.at += 1;
                self.in_object.pop().ok_or(())?;
                if b == b'}' {
                    Token::EndObject
                } else {
                    Token::EndArray
                }
            }
            b'"' | b'\'' => {
                let text = self.string(b)?;
                self.skip_space()?;
                if self.in_object.last() == Some(&true) && self.text.get(self.at) == Some(&b':') {
                    self.at += 1;
                    Token::Name(text)
                } else {
                    Token::Primitive
                }
            }
            b'-' | b'0'..=b'9' => {
                let start = self.at;
                while self
                    .text
                    .get(self.at)
                    .is_some_and(|b| matches!(b, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'))
                {
                    self.at += 1;
                }
                let number = std::str::from_utf8(&self.text[start..self.at]).map_err(drop)?;
                if number.contains(['.', 'e', 'E']) {
                    number.parse::<f64>().map_err(drop)?;
                    Token::Primitive
                } else {
                    let digits = number.strip_prefix('-').unwrap_or(number);
                    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                        return Err(());
                    }
                    Token::Integer(number.parse::<i32>().ok())
                }
            }
            b't' | b'f' | b'n' => {
                let word = [&b"true"[..], b"false", b"null"]
                    .into_iter()
                    .find(|word| self.text[self.at..].starts_with(word))
                    .ok_or(())?;
                self.at += word.len();
                Token::Primitive
            }
            _ => return Err(()),
        };
        Ok(Some(token))
    }

    /// JsonReader.Skip on the token just read.
    fn skip(&mut self, token: &Token) -> Result<(), ()> {
        if !matches!(token, Token::StartObject | Token::StartArray) {
            return Ok(());
        }
        let depth = self.in_object.len();
        while self.in_object.len() >= depth {
            self.next()?.ok_or(())?;
        }
        Ok(())
    }
}

/// PresetArchive.ReadHeaderFromHead's RootType.
fn read_header(text: &[u8]) -> Result<i32, ()> {
    let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(text);
    let mut r = Reader {
        text,
        at: 0,
        in_object: Vec::new(),
    };
    if r.next()? != Some(Token::StartObject) {
        return Ok(SABER);
    }
    loop {
        let Some(Token::Name(name)) = r.next()? else {
            return Ok(SABER);
        };
        if name == "ModVersion" {
            // ReadAsString takes no object or array
            match r.next()? {
                Some(Token::StartObject | Token::StartArray) => return Err(()),
                Some(_) => continue,
                None => return Ok(SABER),
            }
        }
        let Some(value) = r.next()? else {
            return Ok(SABER);
        };
        if name == "RootSettings" && value == Token::StartObject {
            return read_root_type(&mut r);
        }
        if matches!(value, Token::StartObject | Token::StartArray) {
            return Ok(SABER);
        }
    }
}

/// PresetArchive.ReadRootType: the first integer `Type`.
fn read_root_type(r: &mut Reader) -> Result<i32, ()> {
    loop {
        let Some(Token::Name(name)) = r.next()? else {
            return Ok(SABER);
        };
        let Some(value) = r.next()? else {
            return Ok(SABER);
        };
        if let (true, Token::Integer(root)) = (name == "Type", &value) {
            return root.ok_or(());
        }
        r.skip(&value)?;
    }
}

/// PresetArchive.PeekHeader's root type as PresetsStorage takes it (an exception is the default, Saber).
pub fn peek_root_type(bytes: &[u8]) -> i32 {
    if bytes.starts_with(ZIP_SIGNATURE) {
        return match read_zip_entry(bytes, "preset.json", PRESET_JSON_LIMIT) {
            Ok(Some(entry)) => read_header(&entry.data).unwrap_or(SABER),
            _ => SABER,
        };
    }
    read_header(bytes).unwrap_or(SABER)
}

/// A file the module could read: an archive with its preset.json, or JSON text starting an object. The mod lists any
/// .json or .reesaber file (as a saber when it can't tell) and fails when it's equipped.
fn is_preset(bytes: &[u8]) -> bool {
    if bytes.starts_with(ZIP_SIGNATURE) {
        return matches!(
            read_zip_entry(bytes, "preset.json", PRESET_JSON_LIMIT),
            Ok(Some(_))
        );
    }
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    text.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

/// A local preset's id from its bytes (a file's) or its URL: the same file gets the same id, and a changed one another.
fn local_id(bytes: &[u8]) -> f64 {
    let crc = u64::from(crc32_update(0, bytes));
    let length = bytes.len() as u64 & 0xf_ffff;
    -(((length << 32) | crc) as f64) - 1.0
}

fn stem(file_name: &str) -> &str {
    match file_name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file_name,
    }
}

/// The record a local preset keeps (normalize_record's shape): one file, its id the preset's; `link` for a URL's.
fn local_record(id: f64, file_name: &str, root_type: i32, url: Option<&str>) -> Json {
    let mut file = vec![
        ("id".to_owned(), Json::Num(id)),
        ("name".to_owned(), Json::str(file_name)),
        ("rootType".to_owned(), Json::Num(f64::from(root_type))),
    ];
    if let Some(url) = url {
        file.push(("link".to_owned(), Json::str(url)));
    }
    Json::Obj(vec![
        ("id".to_owned(), Json::Num(id)),
        ("name".to_owned(), Json::str(stem(file_name))),
        ("files".to_owned(), Json::Arr(vec![Json::Obj(file)])),
    ])
}

fn kind_error(name: &str, root_type: i32, category: Option<&Category>) -> String {
    let kind = usize::try_from(root_type)
        .ok()
        .and_then(|root| ROOT_NAMES.get(root));
    match (kind, category) {
        (Some(kind), Some(category)) => format!(
            "{name} is a {} preset: the viewer's setup has no {} lists.",
            kind.to_lowercase(),
            category.name.to_lowercase()
        ),
        _ => format!("{name} is a preset of a kind the viewer doesn't know ({root_type})."),
    }
}

/// A picked file (`file_name`) or a URL's answer read as a local preset: its record, or why it can't be one.
pub fn read_local(bytes: &[u8], file_name: &str, url: Option<&str>) -> Result<Json, String> {
    let shown = url.unwrap_or(file_name);
    if bytes.len() > MAX_LOCAL_BYTES {
        return Err(too_big(shown));
    }
    if bytes.is_empty() || !is_preset(bytes) {
        return Err(format!(
            "{shown} isn't a ReeSabers preset (a .reesaber or .json file)."
        ));
    }
    let root_type = peek_root_type(bytes);
    let category = category_of_root(Some(&Json::Num(f64::from(root_type))));
    if !category.is_some_and(|category| category.shown) {
        return Err(kind_error(stem(file_name), root_type, category));
    }
    let id = local_id(url.map_or(bytes, str::as_bytes));
    Ok(local_record(id, file_name, root_type, url))
}

/// A stored local preset's record, if it still is one.
pub fn local_record_of(record: &Json) -> Option<Json> {
    let id = record
        .get("id")
        .and_then(Json::as_f64)
        .filter(|&id| is_local(id))?;
    let file = record
        .get("files")?
        .as_array()?
        .first()
        .filter(|file| is_object(file))?;
    let root = file.get("rootType").and_then(Json::as_f64)?;
    let category = category_of_root(Some(&Json::Num(root)))?;
    let file_name = file.get("name").and_then(Json::as_str)?;
    let url = file.get("link").and_then(Json::as_str);
    (category.shown && file.get("id") == Some(&Json::Num(id)))
        .then(|| local_record(id, file_name, root as i32, url))
}

/// Where a local preset comes from, for its row ("on this device", "from example.com"); None for a portal preset.
pub fn local_origin(record: &Json) -> Option<String> {
    record
        .get("id")
        .and_then(Json::as_f64)
        .filter(|&id| is_local(id))?;
    let link = record
        .get("files")
        .and_then(Json::as_array)
        .and_then(|files| files.first())
        .and_then(|file| file.get("link"))
        .and_then(Json::as_str);
    Some(
        match link.and_then(WebUrl::parse).and_then(|url| url.host()) {
            Some(host) => format!("from {host}"),
            None => "on this device".to_owned(),
        },
    )
}

/// A local preset added to its category's lists that have room; Err when none has.
pub fn add_local(
    mine: &Setup,
    record: &Json,
    source: Source,
    link: Option<&Link>,
) -> Result<Added, String> {
    let file = record
        .get("files")
        .and_then(Json::as_array)
        .and_then(|files| files.first());
    let file_id = file.and_then(|file| file.get("id")).and_then(Json::as_f64);
    let category = category_of_root(file.and_then(|file| file.get("rootType")));
    let (Some(file_id), Some(category)) = (file_id, category) else {
        return Err(kind_error(&js_text(record.get("name")), -1, None));
    };
    let lists: Vec<&str> = category
        .lists
        .iter()
        .copied()
        .filter(|key| mine.list(key).len() < MAX_GROUPS)
        .collect();
    if lists.is_empty() {
        let names: Vec<&str> = category
            .lists
            .iter()
            .filter_map(|key| list_of(key))
            .map(|list| list.name)
            .collect();
        let verb = if names.len() == 1 { "has" } else { "have" };
        return Err(format!(
            "{} already {verb} {MAX_GROUPS} groups.",
            names.join(" and ")
        ));
    }
    Ok(add_file(mine, record, file_id, &lists, source, link))
}

/// A URL that can't be a local preset's.
pub const LOCAL_URL_INVALID: &str = "Enter an http or https link to a .reesaber or .json preset.";

/// The text typed as a preset's URL, as fetched.
pub fn local_url(text: &str) -> Result<String, &'static str> {
    WebUrl::parse(text.trim())
        .filter(|url| matches!(url.scheme().as_str(), "http" | "https") && url.host().is_some())
        .map(|url| url.href())
        .ok_or(LOCAL_URL_INVALID)
}

/// A URL's file name: its path's last part, else its host.
pub fn url_file_name(url: &str) -> String {
    let Some(url) = WebUrl::parse(url) else {
        return url.to_owned();
    };
    let path = url.path();
    let last = path.rsplit('/').next().unwrap_or("");
    let name = percent_encoding::percent_decode_str(last).decode_utf8_lossy();
    if name.is_empty() {
        url.host().unwrap_or_default()
    } else {
        name.into_owned()
    }
}

/// Why a URL's preset didn't come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlFailure<'a> {
    Status(u16),
    /// The browser's fetch threw: no answer, or one the site's CORS keeps from the page.
    Blocked,
    Failed(&'a str),
    TooBig,
}

fn too_big(shown: &str) -> String {
    format!("{shown} is larger than {} MiB.", MAX_LOCAL_BYTES >> 20)
}

pub fn local_url_error(url: &str, failure: UrlFailure) -> String {
    match failure {
        UrlFailure::Status(status) => format!("{url} didn't load: the site answered {status}."),
        UrlFailure::Blocked => format!(
            "{url} didn't load: the site can't be reached, or it doesn't let other sites read its files (CORS)."
        ),
        UrlFailure::Failed(why) => format!("{url} didn't load: {why}"),
        UrlFailure::TooBig => too_big(url),
    }
}

/// A local file preset whose bytes this device lost.
pub fn local_missing(record: Option<&Json>) -> String {
    match record.map(|record| js_text(record.get("name"))) {
        Some(name) => format!("{name} isn't on this device any more: load its file again."),
        None => "A local preset isn't on this device any more: load its file again.".to_owned(),
    }
}

/// A file preset this device couldn't store: it shows until the viewer closes.
pub fn local_not_kept(record: &Json) -> String {
    format!(
        "{} couldn't be kept on this device: load it again next time.",
        js_text(record.get("name"))
    )
}

/// The setup's local presets by name, in its order; `records` by id.
pub fn local_names(setup: &Setup, records: &[(f64, Json)]) -> Vec<String> {
    setup
        .local_ids()
        .into_iter()
        .map(|id| {
            records.iter().find(|(known, _)| *known == id).map_or_else(
                || "a missing local preset".to_owned(),
                |(_, record)| js_text(record.get("name")),
            )
        })
        .collect()
}

/// Why the profile save and the link wait (None: the setup has no local preset).
pub fn local_notice(names: &[String]) -> Option<String> {
    let (last, first) = names.split_last()?;
    let listed = if first.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", first.join(", "))
    };
    Some(if first.is_empty() {
        format!("{listed} is a local preset: remove it to save your setup to your profile or copy a link to it.")
    } else {
        format!("{listed} are local presets: remove them to save your setup to your profile or copy a link to it.")
    })
}

/// What the local presets' controls say.
pub const LOCAL_HINT: &str = "A .reesaber or .json preset from your device or a link shows only here: your profile and your links never get it.";
