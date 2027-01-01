use bsr_shell_core::number::js_parse_float;
use bsr_shell_core::settings::Settings;

use super::{Applier, Call};
use crate::js::{js_or, not_false};

pub(super) const VIEW_KEYS: [&str; 7] = [
    "disableJumps",
    "showNoteModifierVisuals",
    "movementSmoothing",
    "saberOffset",
    "showTreecks",
    "highlightErrors",
    "highlight115s",
];
pub(super) const JUMP_KEYS: [&str; 3] = [
    "noteJumpType",
    "noteJumpStartBeatOffset",
    "noteJumpFixedDuration",
];

const MIN_QUERY_JD: f64 = 5.0;
const MAX_QUERY_JD: f64 = 50.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpKind {
    Replay = 0,
    Dynamic = 1,
    Static = 2,
    Distance = 3,
}

impl JumpKind {
    fn of_setting(value: Option<&str>) -> JumpKind {
        match value {
            Some("dynamic") => JumpKind::Dynamic,
            Some("static") => JumpKind::Static,
            Some("distance") => JumpKind::Distance,
            _ => JumpKind::Replay,
        }
    }

    pub fn code(self) -> f64 {
        self as u8 as f64
    }
}

pub fn query_jd(value: Option<&str>) -> Option<f64> {
    let jd = js_parse_float(value?);
    (MIN_QUERY_JD..=MAX_QUERY_JD).contains(&jd).then_some(jd)
}

impl Applier {
    pub(super) fn view(&self, settings: &Settings) -> Call {
        let highlight = self.preview != Some(true);
        Call::SetView {
            no_jumps: settings.truthy("disableJumps"),
            modifier_visuals: not_false(settings, "showNoteModifierVisuals"),
            smoothing_ms: js_or(settings.num("movementSmoothing"), settings.default_num("movementSmoothing")),
            saber_offset: js_or(settings.num("saberOffset"), settings.default_num("saberOffset")),
            tricks: settings.truthy("showTreecks"),
            highlight_errors: highlight && settings.truthy("highlightErrors"),
            highlight_perfect: highlight && settings.truthy("highlight115s"),
        }
    }

    pub fn set_preview(&mut self, settings: &Settings, on: bool) -> Vec<Call> {
        if self.preview == Some(on) {
            return Vec::new();
        }
        self.preview = Some(on);
        vec![self.view(settings)]
    }

    fn jump_setting(&self, settings: &Settings) -> (JumpKind, f64) {
        let kind = JumpKind::of_setting(
            settings
                .get("noteJumpType")
                .and_then(|value| value.as_str()),
        );
        let value = match kind {
            JumpKind::Replay => 0.0,
            JumpKind::Dynamic => js_or(settings.num("noteJumpStartBeatOffset"), settings.default_num("noteJumpStartBeatOffset")),
            JumpKind::Static => js_or(
                settings.num("noteJumpFixedDuration"),
                settings.default_num("noteJumpFixedDuration"),
            ),
            JumpKind::Distance => js_or(self.slider_jd, 0.0),
        };
        (kind, value)
    }

    pub(super) fn jump_call(&self, settings: &Settings) -> Call {
        let (kind, value) = self.jump_setting(settings);
        Call::SetJump {
            kind: kind.code(),
            value,
        }
    }

    pub fn new_load(&mut self, settings: &Settings, first: bool) -> Vec<Call> {
        let call = match self.query_jd.filter(|_| first) {
            Some(jd) => Call::SetStartJump {
                kind: JumpKind::Distance.code(),
                value: jd,
            },
            None => {
                if !first {
                    self.query_jd = None;
                }
                let (kind, value) = self.jump_setting(settings);
                let kind = if kind == JumpKind::Distance {
                    JumpKind::Replay
                } else {
                    kind
                };
                Call::SetStartJump {
                    kind: kind.code(),
                    value,
                }
            }
        };
        self.session = false;
        vec![call]
    }
}
