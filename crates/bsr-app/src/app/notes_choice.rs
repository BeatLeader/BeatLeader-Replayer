//! The Map view tab's Notes choice and Zen Mode's walls.

use bsr_shell_core::json::Json;
use serde_json::json;

use super::App;
use crate::app::setting_keys as keys;
use crate::load::Source;
use crate::ui::NotesChoice;

impl App {
    pub(super) fn zen_walls_code(&self) -> u32 {
        bsr_shell_core::query::ZenWalls::of_setting(
            self.settings.get(keys::ZEN_WALLS).and_then(Json::as_str),
        )
        .code()
    }

    pub(super) fn notes_choice(&self) -> NotesChoice {
        if self.zen {
            NotesChoice::Zen
        } else if self.pass_through {
            NotesChoice::Pass
        } else {
            NotesChoice::Cut
        }
    }

    /// Auto-cut <-> Pass-through stays in the session; into or out of Zen Mode the level is another one, set up again
    /// on the kept map.
    pub fn set_notes(&mut self, choice: NotesChoice) {
        let zen = choice == NotesChoice::Zen;
        if !zen {
            self.pass_through = choice == NotesChoice::Pass;
        }
        let changed = zen != self.zen;
        self.zen = zen;
        self.event(
            "notes",
            json!({"choice": self.notes_choice().id(), "reload": changed}),
        );
        if !changed {
            let on = self.pass_through;
            return self.set_pass_through(on);
        }
        self.zen_reload();
    }

    /// The preview's session again at the song's time, as a map-view switch on the kept map (no hash needed); a map
    /// still loading loads anew.
    fn zen_reload(&mut self) {
        let from = self
            .pending
            .as_ref()
            .filter(|p| p.loader.is_preview())
            .or(self.load.as_ref());
        let Some(l) = from.filter(|l| l.loader.is_preview()) else {
            return;
        };
        let Source::Preview { map, .. } = l.loader.source.clone() else {
            return;
        };
        let source = Source::Preview {
            map,
            mode: Some(l.loader.mode.clone()),
            difficulty: Some(l.loader.difficulty.clone()),
            pass_through: self.pass_through,
        };
        let swap = !self.opts.no_swap
            && self
                .load
                .as_ref()
                .is_some_and(|l| l.loader.map_ready && l.song_ready);
        let t = self.current_time();
        if swap {
            self.open_swap(source, t);
        } else {
            let gesture = self.load.as_ref().is_some_and(|l| l.gesture);
            self.open(source);
            if let Some(l) = &mut self.load {
                l.start_time = t;
                l.loader.start_time = t;
                l.gesture |= gesture;
            }
        }
    }

    /// A Zen preview playing other walls, or staged, sets its session up again.
    pub(super) fn zen_walls_changed(&mut self) {
        let staged = self.pending.as_ref().is_some_and(|p| p.loader.is_preview());
        let l = if staged {
            self.pending.as_ref()
        } else {
            self.load.as_ref()
        };
        if !l.is_some_and(|l| l.loader.is_preview()) || !self.zen {
            return;
        }
        if staged {
            return self.zen_reload();
        }
        if self
            .player
            .preview_zen()
            .is_some_and(|walls| walls != self.zen_walls_code())
        {
            self.zen_reload();
        }
    }
}
