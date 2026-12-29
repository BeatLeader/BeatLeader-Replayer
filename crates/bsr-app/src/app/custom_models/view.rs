use std::collections::HashMap;
use std::sync::Arc;

use bsr_shell_play::custom_models::beatmods::{self, BrowseQuery};
use bsr_shell_play::custom_models::{
    entry_views, library_line, part_rows, profiles, use_buttons, EntryView, ModelKind, ModelRef,
    PartRow,
};

use super::browse::List;
use super::{default_of, App};

#[derive(Clone, Debug, Default)]
pub struct CustomModelsView {
    pub kinds: Vec<KindView>,
    pub profiles: Vec<(String, String)>,
    pub profile: String,
    pub icons: Arc<HashMap<String, Arc<Vec<u8>>>>,
}

impl CustomModelsView {
    pub fn kind(&self, kind: ModelKind) -> Option<&KindView> {
        self.kinds.iter().find(|k| k.kind == kind)
    }
}

#[derive(Clone, Debug)]
pub struct KindView {
    pub kind: ModelKind,
    pub parts: Vec<PartRow>,
    pub entries: Vec<EntryView>,
    pub line: String,
    pub adding: Option<(String, bool)>,
    pub browse: BrowseView,
}

#[derive(Clone, Debug, Default)]
pub struct BrowseView {
    pub query: BrowseQuery,
    pub cards: Option<Vec<CardView>>,
    pub loading: bool,
    pub error: String,
    pub line: String,
    pub page: usize,
    pub pages: usize,
    pub chips: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CardView {
    pub id: u64,
    pub source: String,
    pub name: String,
    pub sub: String,
    pub title: String,
    pub icon: String,
    pub refusal: Option<String>,
    pub active: Vec<bool>,
    pub page: String,
}

impl App {
    pub(in crate::app) fn custom_models_view(&mut self) -> Arc<CustomModelsView> {
        let serial = self.custom.serial;
        if let Some((at, view)) = &self.custom.view {
            if *at == serial {
                return view.clone();
            }
        }
        let view = Arc::new(self.custom_build_view());
        self.custom.view = Some((serial, view.clone()));
        view
    }

    fn custom_build_view(&self) -> CustomModelsView {
        let custom = &self.custom;
        let library = &custom.kept.library;
        let kinds = ModelKind::ALL
            .into_iter()
            .map(|kind| KindView {
                kind,
                parts: part_rows(&custom.models, library, kind),
                entries: entry_views(&custom.models, library, kind),
                line: library_line(library, kind),
                adding: custom.adds.line(kind).cloned(),
                browse: self.custom_browse_view(kind),
            })
            .collect();
        let profiles_now = self.settings.get(profiles::PROFILES_KEY);
        let current = self
            .settings
            .get(profiles::PROFILE_KEY)
            .map(bsr_shell_core::json::Json::to_js_string)
            .unwrap_or_default();
        let changed = profiles::changed(
            profiles_now,
            &current,
            &|key| self.settings.get(key).cloned(),
            &default_of,
        );
        let options = profiles::options(profiles_now, &current, changed);
        let profile = if options.iter().any(|(name, _)| *name == current) {
            current
        } else {
            String::new()
        };
        CustomModelsView {
            kinds,
            profiles: options,
            profile,
            icons: custom.browse.icons.clone(),
        }
    }

    fn custom_browse_view(&self, kind: ModelKind) -> BrowseView {
        let browse = &self.custom.browse;
        let query = browse.query(kind);
        let asset_type = query.asset_type(kind);
        let error = match browse.list(asset_type) {
            Some(List::Failed(e)) => e.clone(),
            _ => String::new(),
        };
        let loading = matches!(browse.list(asset_type), Some(List::Loading(_)));
        let (Some(assets), Some(page)) = (
            browse.ready(asset_type),
            browse.pages[kind as usize].as_ref(),
        ) else {
            return BrowseView {
                query,
                loading,
                error,
                page: 1,
                pages: 1,
                ..Default::default()
            };
        };
        let selection = self.custom.models.selection();
        let buttons = use_buttons(kind);
        let cards = page
            .shown
            .iter()
            .map(|&index| {
                let asset = &assets[index];
                let source = ModelRef::BeatMods(asset.id);
                CardView {
                    id: asset.id,
                    source: source.text(),
                    name: asset.name.clone(),
                    sub: beatmods::card_sub(asset),
                    title: beatmods::card_title(asset, &assets),
                    icon: asset.icon.clone(),
                    refusal: asset.refusal(),
                    active: buttons
                        .iter()
                        .map(|button| button.active(selection, &source))
                        .collect(),
                    page: beatmods::page_url(asset.id),
                }
            })
            .collect();
        BrowseView {
            chips: beatmods::tag_chips(&assets, &query.tags),
            line: beatmods::browse_line(page),
            page: page.page,
            pages: page.pages,
            query,
            cards: Some(cards),
            loading,
            error,
        }
    }
}
