//! The presets portal: the browser's query and page, and its answers as the sub-tabs say them: a preset's viewer
//! record, a preset file, the browser's page.

use std::str::FromStr;

use bsr_shell_core::json::{self, Json, Object};
use bsr_shell_core::number::{js_number, js_string_to_number, js_trim, to_uint32};
use bsr_shell_core::query::Params;

use crate::convert::id_of;
use crate::scope::Scope;
use crate::setup::normalize_record;

/// The browser's presets per page.
pub const PAGE_SIZE: u32 = 24;
/// Preset files kept for a module restart (some are tens of megabytes).
pub const FILE_CACHE: usize = 4;
/// A browser's page whose answer is no JSON object.
const UNREADABLE_PAGE: &str = "the portal's answer does not read";

/// A request that did not bring what was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure<'a> {
    /// The server's HTTP error status.
    Status(u16),
    /// No answer, or one that does not read: the error's own message.
    Failed(&'a str),
}

/// Why a preset's viewer record is missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordFailure<'a> {
    Request(Failure<'a>),
    /// The answer is no preset record.
    NotRecord,
}

pub fn record_error(preset_id: f64, failure: RecordFailure) -> String {
    let preset = format!("preset {}", js_number(preset_id));
    match failure {
        RecordFailure::Request(Failure::Status(status)) => format!("{preset}: {status}"),
        RecordFailure::Request(Failure::Failed(why)) => why.to_owned(),
        RecordFailure::NotRecord => format!("{preset}: not a preset record"),
    }
}

/// A preset file's download (`link`) that failed.
pub fn file_error(link: &str, failure: Failure) -> String {
    match failure {
        Failure::Status(status) => format!("{link}: {status}"),
        Failure::Failed(why) => why.to_owned(),
    }
}

/// The browser's page that did not load.
pub fn browse_error(failure: Failure) -> String {
    match failure {
        Failure::Status(status) => {
            format!("Presets could not load: the portal answered {status}")
        }
        Failure::Failed(why) => format!("Presets could not load: {why}"),
    }
}

/// The browser's sort: the portal's `sort` and the menu's label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    New,
    Trending,
    Updated,
    Top,
    Downloads,
    Comments,
    Name,
}

impl Sort {
    pub const ALL: [Sort; 7] = [
        Sort::New,
        Sort::Trending,
        Sort::Updated,
        Sort::Top,
        Sort::Downloads,
        Sort::Comments,
        Sort::Name,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Sort::New => "new",
            Sort::Trending => "trending",
            Sort::Updated => "updated",
            Sort::Top => "top",
            Sort::Downloads => "downloads",
            Sort::Comments => "comments",
            Sort::Name => "name",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::New => "Newest",
            Sort::Trending => "Trending",
            Sort::Updated => "Updated",
            Sort::Top => "Top rated",
            Sort::Downloads => "Downloads",
            Sort::Comments => "Comments",
            Sort::Name => "Name",
        }
    }
}

impl FromStr for Sort {
    type Err = ();

    fn from_str(id: &str) -> Result<Sort, ()> {
        Sort::ALL.into_iter().find(|sort| sort.id() == id).ok_or(())
    }
}

/// A tab's browser query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowseQuery {
    pub search: String,
    pub sort: Sort,
    pub desc: bool,
    /// The parts' chips; none chosen asks for the tab's.
    pub parts: u32,
    pub tags: u32,
    pub page: u32,
}

impl Default for BrowseQuery {
    /// The first page of the newest presets, no part chosen.
    fn default() -> BrowseQuery {
        BrowseQuery {
            search: String::new(),
            sort: Sort::New,
            desc: true,
            parts: 0,
            tags: 0,
            page: 1,
        }
    }
}

impl BrowseQuery {
    /// The first page of the tab's newest presets, every part of the tab's chosen.
    pub fn new(scope: Scope) -> BrowseQuery {
        BrowseQuery {
            parts: scope.parts(),
            ..BrowseQuery::default()
        }
    }

    /// GET /reepresets's URL on the API at `api`.
    pub fn url(&self, api: &str, scope: Scope) -> String {
        let mut params = Params::default();
        params.set("page", &self.page.to_string());
        params.set("count", &PAGE_SIZE.to_string());
        params.set("sort", self.sort.id());
        params.set("order", if self.desc { "desc" } else { "asc" });
        let search = js_trim(&self.search);
        if !search.is_empty() {
            params.set("search", search);
        }
        let parts = if self.parts == 0 {
            scope.parts()
        } else {
            self.parts
        };
        params.set("parts", &parts.to_string());
        if self.tags != 0 {
            params.set("tags", &self.tags.to_string());
        }
        format!("{api}/reepresets?{}", params.to_query())
    }
}

/// A card of the browser's page as the browser shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct PortalCard {
    /// The card's preset id, when it is one.
    pub id: Option<f64>,
    pub name: String,
    /// The owner's name, empty for none.
    pub owner: String,
    /// The parts' bits of the preset.
    pub parts: u32,
    pub cover: Option<String>,
    /// The card as a viewer record (normalize_record); None when its id isn't one.
    pub record: Option<Json>,
}

impl PortalCard {
    fn read(card: &Json) -> PortalCard {
        let field = |key: &str| card.get(key);
        let owner = field("owner").filter(|owner| owner.truthy());
        let owner_name = owner.and_then(|owner| owner.get("name"));
        let mut viewer = Object::new();
        let mut put = |key: &str, value: Option<&Json>| {
            if let Some(value) = value {
                viewer.push((key.to_owned(), value.clone()));
            }
        };
        put("id", field("id"));
        put("name", field("name"));
        let no_owner = Json::str("");
        put(
            "author",
            if owner.is_some() {
                owner_name
            } else {
                Some(&no_owner)
            },
        );
        put("files", field("files"));
        PortalCard {
            id: id_of(field("id")),
            name: field("name")
                .filter(|name| **name != Json::Null)
                .map_or_else(String::new, Json::to_js_string),
            owner: owner_name
                .filter(|name| name.truthy())
                .map_or_else(String::new, Json::to_js_string),
            parts: field("parts").map_or(0, |parts| to_uint32(to_number(parts))),
            cover: field("coverLink")
                .filter(|cover| cover.truthy())
                .map(Json::to_js_string),
            record: normalize_record(&Json::Obj(viewer)),
        }
    }
}

/// JS ToNumber.
fn to_number(value: &Json) -> f64 {
    match value {
        Json::Num(n) => *n,
        Json::Bool(b) => f64::from(u8::from(*b)),
        Json::Null => 0.0,
        Json::Str(text) => js_string_to_number(text),
        Json::Arr(_) | Json::Obj(_) => js_string_to_number(&value.to_js_string()),
    }
}

/// The browser's page of presets.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowsePage {
    pub cards: Vec<PortalCard>,
    /// The presets the query finds: the answer's, else the cards'.
    pub total: u32,
}

impl BrowsePage {
    /// GET /reepresets's answer (a 2xx's text); Err: the browser's error line when it is no JSON or null.
    pub fn read(text: &str) -> Result<BrowsePage, String> {
        let body = json::parse(text)
            .ok()
            .filter(|body| *body != Json::Null)
            .ok_or_else(|| browse_error(Failure::Failed(UNREADABLE_PAGE)))?;
        let cards: Vec<PortalCard> = body
            .get("data")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(PortalCard::read)
            .collect();
        let total = body
            .get("metadata")
            .and_then(|metadata| metadata.get("total"))
            .filter(|total| total.truthy())
            .map(to_number)
            .filter(|total| total.is_finite())
            .map_or(cards.len() as u32, |total| total.max(0.0).ceil() as u32);
        Ok(BrowsePage { cards, total })
    }
}

/// The pager's pages for `total` presets (one at least).
pub fn page_count(total: u32) -> u32 {
    total.div_ceil(PAGE_SIZE).max(1)
}
