use bsr_shell_core::json::Json;
use bsr_shell_play::custom_models::beatmods::BrowseQuery;
use bsr_shell_play::custom_models::{
    choice_settings, profiles, use_buttons, ModelKind, ModelRef, Part,
};

use super::super::App;
use super::default_of;

#[derive(Clone, Debug)]
pub enum CustomAction {
    Choose(Part, String),
    Use {
        kind: ModelKind,
        button: usize,
        source: String,
    },
    Remove(String),
    AddUrl(ModelKind, String),
    Browse(ModelKind, BrowseQuery),
    ProfileApply(String),
    ProfileSave(String),
    ProfileRename(String, String),
    ProfileDelete(String),
}

impl CustomAction {
    pub(crate) fn script(arg: &str) -> Option<CustomAction> {
        let (step, rest) = arg.split_once(':')?;
        match step {
            "use" => {
                let mut parts = rest.splitn(3, ':');
                let kind = parts.next()?.parse().ok()?;
                let button = parts.next()?.parse().ok()?;
                let source = parts.next()?.to_owned();
                Some(CustomAction::Use {
                    kind,
                    button,
                    source,
                })
            }
            "choose" => {
                let (id, value) = rest.split_once(':')?;
                let part = Part::ALL.into_iter().find(|p| p.id() == id)?;
                Some(CustomAction::Choose(part, value.to_owned()))
            }
            "save" => Some(CustomAction::ProfileSave(rest.to_owned())),
            "profile" => Some(CustomAction::ProfileApply(rest.to_owned())),
            _ => None,
        }
    }
}

impl App {
    fn custom_apply(&mut self, pairs: Vec<(&'static str, Json)>) {
        for (key, value) in pairs {
            self.set(key, value);
        }
        self.custom.models.retry();
        self.custom.serial += 1;
    }

    pub(super) fn custom_use(&mut self, kind: ModelKind, button: usize, source: &str) {
        if let Some(button) = use_buttons(kind).get(button) {
            self.custom_apply(button.settings(&ModelRef::parse(source)));
        }
    }

    fn custom_remove(&mut self, md5: &str) {
        let Some(entry) = self.custom.kept.library.get(md5).cloned() else {
            return;
        };
        let refs = [entry.md5.clone(), entry.source().text()];
        for part in Part::of(entry.kind) {
            let value = self
                .settings
                .get(part.key())
                .map(Json::to_js_string)
                .unwrap_or_default();
            if refs.contains(&value) {
                self.set(part.key(), Json::str(""));
            }
        }
        self.custom.kept.remove(md5);
        self.custom.models.retry();
        self.custom.serial += 1;
    }

    fn custom_profile(&mut self, action: &CustomAction) {
        let profiles_now = self.settings.get(profiles::PROFILES_KEY).cloned();
        let current = self
            .settings
            .get(profiles::PROFILE_KEY)
            .map(Json::to_js_string)
            .unwrap_or_default();
        match action {
            CustomAction::ProfileApply(name) if name.is_empty() => {
                self.set(profiles::PROFILE_KEY, Json::str(""));
            }
            CustomAction::ProfileApply(name) => {
                let Some(pairs) = profiles::apply(profiles_now.as_ref(), name, &default_of) else {
                    return;
                };
                for (key, value) in pairs {
                    self.set(&key, value);
                }
                self.custom.models.retry();
            }
            CustomAction::ProfileSave(name) => {
                let saved = profiles::save(profiles_now.as_ref(), name, &|key| {
                    self.settings.get(key).cloned()
                });
                self.set(profiles::PROFILES_KEY, saved);
                self.set(profiles::PROFILE_KEY, Json::str(name));
            }
            CustomAction::ProfileRename(from, to) => {
                let renamed = profiles::rename(profiles_now.as_ref(), from, to);
                self.set(profiles::PROFILES_KEY, renamed);
                if current == *from {
                    self.set(profiles::PROFILE_KEY, Json::str(to));
                }
            }
            CustomAction::ProfileDelete(name) => {
                let left = profiles::remove(profiles_now.as_ref(), name);
                self.set(profiles::PROFILES_KEY, left);
                if current == *name {
                    self.set(profiles::PROFILE_KEY, Json::str(""));
                }
            }
            _ => {}
        }
        self.custom.serial += 1;
    }

    pub(in crate::app) fn custom_action(&mut self, action: CustomAction) {
        match action {
            CustomAction::Choose(part, value) => self.custom_apply(choice_settings(part, &value)),
            CustomAction::Use {
                kind,
                button,
                source,
            } => self.custom_use(kind, button, &source),
            CustomAction::Remove(md5) => self.custom_remove(&md5),
            CustomAction::AddUrl(kind, url) => self.custom_add_url(kind, &url),
            CustomAction::Browse(kind, query) => self.custom_browse(kind, query),
            profile => self.custom_profile(&profile),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_steps() {
        assert!(matches!(
            CustomAction::script("use:saber:1:beatmods:7394"),
            Some(CustomAction::Use { kind: ModelKind::Saber, button: 1, source }) if source == "beatmods:7394"
        ));
        assert!(
            matches!(CustomAction::script("save:Mix"), Some(CustomAction::ProfileSave(n)) if n == "Mix")
        );
        assert!(
            matches!(CustomAction::script("profile:"), Some(CustomAction::ProfileApply(n)) if n.is_empty())
        );
        assert!(matches!(
            CustomAction::script("choose:trailLeft:none"),
            Some(CustomAction::Choose(Part::TrailLeft, v)) if v == "none"
        ));
        assert!(matches!(
            CustomAction::script("choose:saberRight:beatmods:7976"),
            Some(CustomAction::Choose(Part::SaberRight, v)) if v == "beatmods:7976"
        ));
        assert!(CustomAction::script("choose:hand:none").is_none());
        assert!(CustomAction::script("browse:saber").is_none());
        assert!(CustomAction::script("use:saber:x:y").is_none());
    }
}
