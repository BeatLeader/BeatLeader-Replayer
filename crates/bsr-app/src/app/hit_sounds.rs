use std::path::PathBuf;

use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD};
use base64::engine::DecodePaddingMode;
use base64::{alphabet, Engine};
use bsr_player::Player;
use bsr_shell_core::json::Json;
use bsr_shell_play::hitplan::Choice;
use serde_json::json;

use super::startup::fetch_data;
use super::App;
use crate::app::setting_keys as keys;
use crate::audio::hit_sounds;
use crate::ui::Icon;

/// atob's leniency: padding optional, trailing bits ignored.
const ATOB: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// atob: whitespace skipped, the data ends at the first '='.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut symbols: Vec<u8> = text
        .bytes()
        .take_while(|&c| c != b'=')
        .filter(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c'))
        .collect();
    if symbols.len() % 4 == 1 {
        symbols.pop();
    }
    ATOB.decode(symbols).ok()
}

/// `settings`: (sound delay, real hit sounds, game bad-cut sound), as `App::hit_inputs` reads them.
pub(super) fn with_hit_inputs<R>(
    player: &Player,
    settings: (f64, bool, bool),
    use_inputs: impl FnOnce(&hit_sounds::Inputs) -> R,
) -> R {
    let (sound_delay, real, bad_game) = settings;
    let cut = || player.cut_sounds();
    let times = || player.hit_times(true);
    let envelopes = || player.cut_sound_envelopes();
    use_inputs(&hit_sounds::Inputs {
        sound_delay,
        real,
        bad_game,
        cut_sounds: &cut,
        hit_times: &times,
        envelopes: &envelopes,
    })
}

impl App {
    pub(super) fn hit_inputs(&self) -> (f64, bool, bool) {
        let sound_delay = self.settings.num(keys::SOUND_DELAY);
        (
            if sound_delay.is_nan() {
                0.0
            } else {
                sound_delay
            },
            self.settings.truthy(keys::REAL_HITSOUNDS),
            self.settings.is(keys::BAD_CUT_SOUND, "game"),
        )
    }

    pub(super) fn refresh_hit_times(&mut self) {
        if !self
            .load
            .as_ref()
            .is_some_and(|l| l.loader.session.is_some())
        {
            return;
        }
        let settings = self.hit_inputs();
        with_hit_inputs(&self.player, settings, |inputs| {
            self.hit_sounds.refresh_times(&mut self.audio, inputs)
        });
    }

    pub(super) fn refresh_hit_buffer(&mut self) {
        let choice = Choice::from_setting(
            self.settings
                .get(keys::HIT_SOUND_CHOICE)
                .and_then(Json::as_str)
                .unwrap_or("click"),
        );
        let custom = self
            .settings
            .get(keys::HIT_SOUND)
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .and_then(decode_base64);
        if (choice == Choice::Game || self.settings.is(keys::BAD_CUT_SOUND, "game"))
            && self.hit_sounds.game.is_none()
            && self.sfx.is_none()
        {
            self.sfx = Some(fetch_data(&mut self.net, self.data.sfx()));
        }
        let result = self.hit_sounds.set_choice(choice, custom.as_deref());
        self.event("hitSound", json!({"choice": format!("{choice:?}"), "customBytes": custom.as_ref().map(Vec::len), "ok": result.is_ok()}));
        if let Err(e) = result {
            eprintln!("hit sound: {e}");
            // An undecodable custom sound is dropped; the choice stays.
            if choice == Choice::Custom && custom.is_some() {
                self.notify(
                    &format!("The hit sound file does not play: {e}"),
                    Some(Icon::FileImport),
                );
                self.set(keys::HIT_SOUND, Json::str(""));
            }
        }
        self.refresh_hit_times();
    }

    /// hitsoundName is written without listeners, hitSound through its listener, which decodes it. A cancel with no
    /// stored sound while Custom is chosen goes back to the choice before.
    pub(super) fn hit_sound_chosen(&mut self, path: Option<&PathBuf>) {
        let stored = self
            .settings
            .get(keys::HIT_SOUND)
            .and_then(Json::as_str)
            .is_some_and(|b| !b.is_empty());
        let Some(path) = path else {
            if !stored && self.settings.is(keys::HIT_SOUND_CHOICE, "custom") {
                let back = self
                    .hit_sound_previous
                    .clone()
                    .unwrap_or_else(|| "click".into());
                self.event("hitSoundCancel", json!({"back": back}));
                self.set(keys::HIT_SOUND_CHOICE, Json::str(&back));
            }
            return;
        };
        match std::fs::read(path) {
            Ok(bytes) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.event("hitSoundFile", json!({"name": name, "bytes": bytes.len()}));
                self.settings.write(keys::HITSOUND_NAME, Json::str(&name));
                self.set(keys::HIT_SOUND, Json::str(&STANDARD.encode(&bytes)));
            }
            Err(e) => self.notify(
                &format!("The hit sound file can't be read ({e})"),
                Some(Icon::FileImport),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_as_atob() {
        assert_eq!(decode_base64("aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(decode_base64(" aG\nk ").as_deref(), Some(&b"hi"[..]));
        assert_eq!(decode_base64("aGkx=garbage!").as_deref(), Some(&b"hi1"[..]));
        assert_eq!(decode_base64("aGkxQ").as_deref(), Some(&b"hi1"[..]));
        assert_eq!(decode_base64("aG!k"), None);
        assert_eq!(STANDARD.encode(b"hi"), "aGk=");
    }
}
