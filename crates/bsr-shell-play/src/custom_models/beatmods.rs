use std::str::FromStr;

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::query::Params;

use super::library::BeatModsInfo;
use super::{percent_decode, url_encoded, ModelKind, MAX_BYTES};

pub const API: &str = "https://beatmods.com/api/trpc/";
pub const PAGE: &str = "https://beatmods.com/assets/";
pub const PAGE_SIZE: usize = 12;
const TAG_CHIPS: usize = 8;

pub fn platforms(kind: ModelKind) -> &'static [(&'static str, &'static str)] {
    match kind {
        ModelKind::Saber => &[("saber_saber", "PC"), ("saber_whacker", "Quest")],
        ModelKind::Note => &[("note_bloq", "PC"), ("note_cyoob", "Quest")],
        ModelKind::Wall => &[("wall_box", "Quest")],
    }
}

pub fn kind_of_type(asset_type: &str) -> Option<ModelKind> {
    ModelKind::ALL
        .into_iter()
        .find(|kind| platforms(*kind).iter().any(|(t, _)| *t == asset_type))
}

fn input(query: Json) -> String {
    let mut params = Params::default();
    params.set(
        "input",
        &Json::Obj(vec![("json".into(), query)]).stringify(),
    );
    params.to_query()
}

// BeatMods' getAssets ignores search and sort.
pub fn list_url(asset_type: &str) -> String {
    let query = Json::Obj(vec![("type".into(), Json::str(asset_type))]);
    format!("{API}v3.assets.getAssets?{}", input(query))
}

pub fn page_url(id: u64) -> String {
    format!("{PAGE}{id}")
}

pub fn asset_url(id: u64) -> String {
    let query = Json::Obj(vec![("id".into(), Json::Num(id as f64))]);
    format!("{API}v3.assets.getAssetById?{}", input(query))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub id: u64,
    pub asset_type: String,
    pub name: String,
    pub description: String,
    pub uploader: String,
    pub icon: String,
    pub license: String,
    pub md5: String,
    pub size: u64,
    pub download: String,
    pub verified: bool,
    pub tags: Vec<String>,
    pub alternates: Vec<u64>,
    pub created: String,
    pub updated: String,
}

fn text(json: &Json, key: &str) -> String {
    json.get(key)
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn id_of(json: Option<&Json>) -> Option<u64> {
    let n = json?.as_f64()?;
    (n >= 1.0 && n.fract() == 0.0 && n < 9e15).then_some(n as u64)
}

impl Asset {
    pub fn read(json: &Json) -> Option<Asset> {
        let id = id_of(json.get("id"))?;
        let uploader = json.get("uploader");
        let uploader = uploader
            .map(|u| text(u, "displayName"))
            .filter(|name| !name.is_empty())
            .or_else(|| uploader.map(|u| text(u, "username")))
            .unwrap_or_default();
        let list = |key: &str| json.get(key).and_then(Json::as_array).unwrap_or(&[]);
        Some(Asset {
            id,
            asset_type: text(json, "type"),
            name: text(json, "name"),
            description: text(json, "description"),
            uploader,
            icon: url_encoded(
                list("iconUrls")
                    .first()
                    .and_then(Json::as_str)
                    .unwrap_or_default(),
            ),
            license: text(json, "license"),
            md5: text(json, "fileHash").to_ascii_lowercase(),
            size: json
                .get("fileSize")
                .and_then(Json::as_f64)
                .filter(|n| *n >= 0.0)
                .unwrap_or(0.0) as u64,
            download: url_encoded(&text(json, "downloadUrl")),
            verified: text(json, "status") == "verified",
            tags: list("tags")
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect(),
            alternates: list("linkedIds")
                .iter()
                .filter(|link| link.get("linkType").and_then(Json::as_str) == Some("alternate"))
                .filter_map(|link| id_of(link.get("id")))
                .collect(),
            created: text(json, "createdAt"),
            updated: text(json, "updatedAt"),
        })
    }

    pub fn kind(&self) -> Option<ModelKind> {
        kind_of_type(&self.asset_type)
    }

    pub fn file_name(&self) -> String {
        let last = self.download.rsplit('/').next().unwrap_or_default();
        let decoded = percent_decode(last);
        if decoded.is_empty() {
            format!(
                "{}.{}",
                self.name,
                self.asset_type.rsplit('_').next().unwrap_or("bin")
            )
        } else {
            decoded
        }
    }

    pub fn icon_is_video(&self) -> bool {
        is_video(&self.icon)
    }

    pub fn info(&self) -> BeatModsInfo {
        BeatModsInfo {
            id: self.id,
            name: self.name.clone(),
            icon: self.icon.clone(),
            uploader: self.uploader.clone(),
        }
    }

    pub fn refusal_for(&self, kind: ModelKind) -> Option<String> {
        kind_error(kind, &self.asset_type, &self.name).or_else(|| self.refusal())
    }

    pub fn refusal(&self) -> Option<String> {
        if self.size > MAX_BYTES {
            return Some(format!("{} exceeds 64 MiB.", self.name));
        }
        if !self.download.starts_with("https://") {
            return Some(format!("{} has no download.", self.name));
        }
        None
    }

    fn matches(&self, words: &[String]) -> bool {
        let fields = [&self.name, &self.uploader]
            .into_iter()
            .chain(self.tags.iter())
            .map(|field| field.to_lowercase())
            .collect::<Vec<_>>();
        words
            .iter()
            .all(|word| fields.iter().any(|field| field.contains(word.as_str())))
    }
}

pub fn kind_error(kind: ModelKind, asset_type: &str, name: &str) -> Option<String> {
    (kind_of_type(asset_type) != Some(kind)).then(|| format!("{name} is not a {}.", kind.id()))
}

pub fn is_video(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".mp4") || lower.ends_with(".webm")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure<'a> {
    Status(u16),
    Failed(&'a str),
    // BeatMods sends no CORS headers for this site.
    Blocked,
}

pub fn list_error(failure: Failure) -> String {
    match failure {
        Failure::Status(status) => format!("BeatMods answered HTTP {status}."),
        Failure::Failed(why) => format!("BeatMods could not load: {why}"),
        Failure::Blocked => {
            "The BeatMods list can't load on this site yet. Add files instead.".into()
        }
    }
}

fn result(text: &str) -> Result<Json, String> {
    let unread = || list_error(Failure::Failed("the answer does not read"));
    let body = json::parse(text).map_err(|_| unread())?;
    body.get("result")
        .and_then(|r| r.get("data"))
        .and_then(|d| d.get("json"))
        .cloned()
        .ok_or_else(unread)
}

pub fn read_list(text: &str) -> Result<Vec<Asset>, String> {
    let data = result(text)?;
    Ok(data
        .get("assets")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(Asset::read)
        .collect())
}

pub fn read_asset(text: &str) -> Result<Asset, String> {
    let data = result(text)?;
    Asset::read(&data).ok_or_else(|| list_error(Failure::Failed("no such model")))
}

pub fn download_error(name: &str, failure: Failure) -> String {
    match failure {
        Failure::Status(status) => format!("{name} download: HTTP {status}"),
        Failure::Failed(why) => format!("{name} download: {why}"),
        Failure::Blocked => list_error(Failure::Blocked),
    }
}

pub fn mismatch_error(name: &str) -> String {
    format!("{name}: the download doesn't match BeatMods' file.")
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Newest,
    Updated,
    Name,
    Author,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Newest, Sort::Updated, Sort::Name, Sort::Author];

    pub fn id(self) -> &'static str {
        match self {
            Sort::Newest => "newest",
            Sort::Updated => "updated",
            Sort::Name => "name",
            Sort::Author => "author",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Newest => "Newest",
            Sort::Updated => "Updated",
            Sort::Name => "Name",
            Sort::Author => "Author",
        }
    }
}

impl FromStr for Sort {
    type Err = ();

    fn from_str(id: &str) -> Result<Sort, ()> {
        Sort::ALL.into_iter().find(|s| s.id() == id).ok_or(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowseQuery {
    pub search: String,
    pub platform: usize,
    pub tags: Vec<String>,
    pub sort: Sort,
    pub page: usize,
}

impl BrowseQuery {
    pub fn asset_type(&self, kind: ModelKind) -> &'static str {
        let list = platforms(kind);
        list.get(self.platform).unwrap_or(&list[0]).0
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(vec![
            ("search".into(), Json::str(&self.search)),
            ("platform".into(), Json::Num(self.platform as f64)),
            (
                "tags".into(),
                Json::Arr(self.tags.iter().map(|t| Json::str(t)).collect()),
            ),
            ("sort".into(), Json::str(self.sort.id())),
            ("page".into(), Json::Num(self.page.max(1) as f64)),
        ])
    }

    pub fn from_json(json: &Json) -> BrowseQuery {
        BrowseQuery {
            search: json
                .get("search")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            platform: json
                .get("platform")
                .and_then(Json::as_f64)
                .unwrap_or(0.0)
                .max(0.0) as usize,
            tags: json
                .get("tags")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(Json::as_str)
                .map(str::to_owned)
                .collect(),
            sort: json
                .get("sort")
                .and_then(Json::as_str)
                .and_then(|s| s.parse().ok())
                .unwrap_or_default(),
            page: json
                .get("page")
                .and_then(Json::as_f64)
                .unwrap_or(1.0)
                .max(1.0) as usize,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowsePage {
    pub shown: Vec<usize>,
    pub total: usize,
    pub page: usize,
    pub pages: usize,
}

fn lower(text: &str) -> String {
    text.to_lowercase()
}

pub fn browse(assets: &[Asset], query: &BrowseQuery) -> BrowsePage {
    let words: Vec<String> = query.search.split_whitespace().map(lower).collect();
    let mut found: Vec<usize> = assets
        .iter()
        .enumerate()
        .filter(|(_, a)| a.verified && a.matches(&words))
        .filter(|(_, a)| query.tags.iter().all(|t| a.tags.contains(t)))
        .map(|(k, _)| k)
        .collect();
    let key = |k: &usize| &assets[*k];
    match query.sort {
        Sort::Newest => found.sort_by(|a, b| {
            key(b)
                .created
                .cmp(&key(a).created)
                .then(key(b).id.cmp(&key(a).id))
        }),
        Sort::Updated => found.sort_by(|a, b| {
            key(b)
                .updated
                .cmp(&key(a).updated)
                .then(key(b).id.cmp(&key(a).id))
        }),
        Sort::Name => found.sort_by_cached_key(|k| (lower(&assets[*k].name), assets[*k].id)),
        Sort::Author => {
            found.sort_by_cached_key(|k| (lower(&assets[*k].uploader), lower(&assets[*k].name)))
        }
    }
    let total = found.len();
    let pages = total.div_ceil(PAGE_SIZE).max(1);
    let page = query.page.clamp(1, pages);
    let shown = found
        .into_iter()
        .skip((page - 1) * PAGE_SIZE)
        .take(PAGE_SIZE)
        .collect();
    BrowsePage {
        shown,
        total,
        page,
        pages,
    }
}

pub fn tag_chips(assets: &[Asset], chosen: &[String]) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for tag in assets.iter().filter(|a| a.verified).flat_map(|a| &a.tags) {
        match counts.iter_mut().find(|(t, _)| t == tag) {
            Some((_, n)) => *n += 1,
            None => counts.push((tag.clone(), 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut chips: Vec<String> = counts.into_iter().take(TAG_CHIPS).map(|(t, _)| t).collect();
    for tag in chosen {
        if !chips.contains(tag) {
            chips.push(tag.clone());
        }
    }
    chips
}

pub fn browse_line(page: &BrowsePage) -> String {
    match page.total {
        0 => "No model matches.".into(),
        1 => "1 model".into(),
        n => format!("{n} models"),
    }
}

pub fn card_sub(asset: &Asset) -> String {
    let mut parts = Vec::new();
    if !asset.uploader.is_empty() {
        parts.push(format!("by {}", asset.uploader));
    }
    if !asset.tags.is_empty() {
        parts.push(asset.tags.join(", "));
    }
    parts.join(" · ")
}

pub fn card_title(asset: &Asset, assets: &[Asset]) -> String {
    let mut lines = Vec::new();
    if !asset.description.trim().is_empty() {
        lines.push(asset.description.trim().to_owned());
    }
    let alternates: Vec<&str> = asset
        .alternates
        .iter()
        .filter_map(|id| assets.iter().find(|a| a.id == *id))
        .map(|a| a.name.as_str())
        .collect();
    if !alternates.is_empty() {
        lines.push(format!("Also as: {}", alternates.join(", ")));
    }
    if !asset.license.is_empty() {
        lines.push(format!("License: {}", asset.license));
    }
    lines.join("\n")
}
