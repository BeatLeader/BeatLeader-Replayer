use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bsr_shell_play::custom_models::beatmods::{self, Asset, BrowsePage, BrowseQuery};
use bsr_shell_play::custom_models::ModelKind;

use super::super::App;
use super::failure_of;
use crate::net::{Cache, Reply};

pub(super) enum List {
    Loading(u64),
    Ready(Arc<Vec<Asset>>),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Browse {
    pub(super) lists: HashMap<&'static str, List>,
    pub(super) queries: [Option<BrowseQuery>; 3],
    pub(super) pages: [Option<BrowsePage>; 3],
    requested_icons: HashSet<String>,
    icon_requests: HashMap<u64, String>,
    pub(super) icons: Arc<HashMap<String, Arc<Vec<u8>>>>,
}

impl Browse {
    pub(super) fn query(&self, kind: ModelKind) -> BrowseQuery {
        self.queries[kind as usize].clone().unwrap_or(BrowseQuery {
            page: 1,
            ..Default::default()
        })
    }

    pub(super) fn list(&self, asset_type: &str) -> Option<&List> {
        self.lists.get(asset_type)
    }

    pub(super) fn ready(&self, asset_type: &str) -> Option<Arc<Vec<Asset>>> {
        match self.lists.get(asset_type) {
            Some(List::Ready(assets)) => Some(assets.clone()),
            _ => None,
        }
    }

    pub(super) fn asset(&self, kind: ModelKind, id: u64) -> Option<Asset> {
        beatmods::platforms(kind)
            .iter()
            .find_map(|(t, _)| self.ready(t)?.iter().find(|a| a.id == id).cloned())
    }

    fn refresh(&mut self, kind: ModelKind) {
        let query = self.query(kind);
        self.pages[kind as usize] = self
            .ready(query.asset_type(kind))
            .map(|assets| beatmods::browse(&assets, &query));
    }
}

fn icon_allowed(url: &str) -> bool {
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    (host == "beatmods.com" || host.ends_with(".beatmods.com")) && !beatmods::is_video(url)
}

impl App {
    pub(super) fn custom_browse(&mut self, kind: ModelKind, query: BrowseQuery) {
        let asset_type = query.asset_type(kind);
        self.custom.browse.queries[kind as usize] = Some(query);
        if matches!(
            self.custom.browse.list(asset_type),
            None | Some(List::Failed(_))
        ) {
            let request = self
                .net
                .get(&beatmods::list_url(asset_type), Cache::Mutable, false);
            self.custom
                .browse
                .lists
                .insert(asset_type, List::Loading(request));
        }
        self.custom.browse.refresh(kind);
        self.custom_want_icons(kind);
        self.custom.serial += 1;
    }

    fn custom_want_icons(&mut self, kind: ModelKind) {
        let query = self.custom.browse.query(kind);
        let (Some(page), Some(assets)) = (
            self.custom.browse.pages[kind as usize].as_ref(),
            self.custom.browse.ready(query.asset_type(kind)),
        ) else {
            return;
        };
        let urls: Vec<String> = page
            .shown
            .iter()
            .map(|&index| assets[index].icon.clone())
            .collect();
        for url in urls {
            self.custom_want_icon(&url);
        }
    }

    pub(super) fn custom_want_icon(&mut self, url: &str) {
        if url.is_empty() || self.custom.browse.requested_icons.contains(url) || !icon_allowed(url)
        {
            return;
        }
        self.custom.browse.requested_icons.insert(url.to_owned());
        let request = self.net.get(url, Cache::Immutable, false);
        self.custom
            .browse
            .icon_requests
            .insert(request, url.to_owned());
    }

    pub(super) fn custom_browse_reply(&mut self, reply: &Reply) -> bool {
        if let Some(url) = self.custom.browse.icon_requests.remove(&reply.id) {
            if let Ok(bytes) = &reply.result {
                Arc::make_mut(&mut self.custom.browse.icons).insert(url, Arc::new(bytes.clone()));
                self.custom.serial += 1;
            }
            return true;
        }
        let Some(asset_type) = self
            .custom
            .browse
            .lists
            .iter()
            .find(|(_, list)| matches!(list, List::Loading(id) if *id == reply.id))
            .map(|(t, _)| *t)
        else {
            return false;
        };
        let list = match &reply.result {
            Ok(bytes) => match beatmods::read_list(&String::from_utf8_lossy(bytes)) {
                Ok(assets) => List::Ready(Arc::new(assets)),
                Err(e) => List::Failed(e),
            },
            Err(e) => List::Failed(beatmods::list_error(failure_of(reply, e))),
        };
        self.custom.browse.lists.insert(asset_type, list);
        if let Some(kind) = beatmods::kind_of_type(asset_type) {
            self.custom.browse.refresh(kind);
            self.custom_want_icons(kind);
        }
        self.custom.serial += 1;
        true
    }
}
