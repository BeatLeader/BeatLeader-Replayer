use std::str::FromStr;

use bsr_shell_core::json::Json;

use super::App;

/// --script's actions: "seek:<t>", "speed:<rate>", "pause", "resume", "set:<key>=<json>".
enum ScriptAction {
    Seek(f64),
    Speed(f64),
    TogglePlay,
    Set(String, Json),
    /// "set:" without a value.
    Nothing,
}

struct UnknownAction;

impl FromStr for ScriptAction {
    type Err = UnknownAction;

    fn from_str(text: &str) -> Result<ScriptAction, UnknownAction> {
        let (name, arg) = text.split_once(':').unwrap_or((text, ""));
        Ok(match name {
            "seek" => ScriptAction::Seek(arg.parse().unwrap_or(0.0)),
            "speed" => ScriptAction::Speed(arg.parse().unwrap_or(1.0)),
            "pause" | "resume" => ScriptAction::TogglePlay,
            "set" => match arg.split_once('=') {
                Some((key, value)) => ScriptAction::Set(
                    key.to_owned(),
                    bsr_shell_core::json::parse(value).unwrap_or_else(|_| Json::str(value)),
                ),
                None => ScriptAction::Nothing,
            },
            _ => return Err(UnknownAction),
        })
    }
}

impl App {
    /// The actions due at the wall time since playback.
    pub(super) fn run_script(&mut self) {
        let Some(since) = self.playing_since else {
            return;
        };
        let wall = self.audio.now() - since;
        while self.script_at < self.opts.script.len() && self.opts.script[self.script_at].0 <= wall
        {
            let text = self.opts.script[self.script_at].1.clone();
            self.script_at += 1;
            match text.parse::<ScriptAction>() {
                Ok(ScriptAction::Seek(t)) => self.seek(t),
                Ok(ScriptAction::Speed(rate)) => self.set_speed(rate),
                Ok(ScriptAction::TogglePlay) => self.toggle_play(),
                Ok(ScriptAction::Set(key, value)) => self.set(&key, value),
                Ok(ScriptAction::Nothing) => {}
                Err(UnknownAction) => eprintln!("script: unknown action {text}"),
            }
        }
    }
}
