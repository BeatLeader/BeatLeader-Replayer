use std::path::PathBuf;
use std::str::FromStr;

use bsr_shell_core::json::Json;
use winit::event::TouchPhase;
use winit::keyboard::KeyCode;

use crate::cli::home_path;
use crate::platform::{FileDialog, TRAITS};
use crate::ui::{LiveScript, NotesChoice, Popover, RandomAction, ReeScript, Tab};

/// A --ui-script entry: an action at seconds since the window opened.
#[derive(Clone)]
pub(super) struct ScriptStep {
    pub(super) at: f64,
    pub(super) text: String,
    pub(super) action: UiAction,
}

impl ScriptStep {
    pub(super) fn parse(at: f64, text: String) -> ScriptStep {
        let action = UiAction::parse(&text);
        ScriptStep { at, text, action }
    }
}

#[derive(Clone)]
pub(super) enum UiAction {
    Key(Option<KeyCode>),
    Wheel(Option<[f64; 3]>),
    Device(DeviceAction),
    ContextMenu(Option<[f32; 2]>),
    CopyLink { with_time: bool, with_camera: bool },
    CopyAppLink,
    Link(String),
    DropHover(bool),
    Random(RandomAction),
    OpenBox,
    CloseBox,
    MapsTab(bool),
    OpenText(String),
    Submit,
    Settings { open: bool, tab: Tab },
    Popover(Option<Popover>),
    PickerOpen(bool),
    MoveCursor(Option<[f32; 2]>),
    TogglePlay,
    Seek(f64),
    PassThrough(bool),
    Notes(NotesChoice),
    Section(Option<(Tab, String)>),
    Pov(bool),
    Set(Option<(String, Json)>),
    UiShot(PathBuf),
    ReeSabers(Option<ReeScript>),
    LeaderboardOpen(bool),
    Score(String),
    BackToPreview,
    MapViewStep(Option<(usize, i32)>),
    Bookmark(i32),
    Precision(Option<[[u32; 2]; 2]>),
    Prefetch(String),
    GlassBench,
    Dialog(DialogButton),
    SeekBeforeSlow,
    LeaderboardPick(usize),
    MapsLocal(bool),
    MapsWip(bool),
    MapsFilter(String),
    MyMap(usize),
    PlaylistPicker,
    PlaylistStep(i32),
    PlaylistInfo,
    Live(Option<LiveScript>),
    X11Keys(String),
    Window(WindowChange),
    Exit,
    Unknown,
}

#[derive(Clone)]
pub(super) enum DeviceAction {
    Touch {
        phase: TouchPhase,
        /// Id and position in points; the action does nothing without all three.
        finger: Option<(u64, f64, f64)>,
    },
    Tap {
        x: f64,
        y: f64,
    },
    Drag {
        from: (f64, f64),
        to: (f64, f64),
        seconds: f64,
    },
    Pinch {
        center: (f64, f64),
        from: f64,
        to: f64,
        seconds: f64,
    },
    Type(String),
    Orient(String),
    DismissPicker,
    MemoryWarning,
    OpenOwnLink(String),
}

#[derive(Clone)]
pub(super) enum DialogButton {
    File(FileDialog),
    MapsFolder,
    HsvExport,
    Unknown(String),
}

#[derive(Clone)]
pub(super) enum WindowChange {
    Minimize,
    Restore,
    Hide,
    Show,
    Unknown(String),
}

fn numbers<T: FromStr>(text: &str) -> Vec<T> {
    text.split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect()
}

fn pair(text: &str) -> Option<[f32; 2]> {
    let v: Vec<f32> = numbers(text);
    (v.len() == 2).then(|| [v[0], v[1]])
}

fn key_code(name: &str) -> Option<KeyCode> {
    Some(match name {
        "O" => KeyCode::KeyO,
        "M" => KeyCode::KeyM,
        "H" => KeyCode::KeyH,
        "K" => KeyCode::KeyK,
        "J" => KeyCode::KeyJ,
        "L" => KeyCode::KeyL,
        "Up" => KeyCode::ArrowUp,
        "Down" => KeyCode::ArrowDown,
        "Comma" => KeyCode::Comma,
        "Period" => KeyCode::Period,
        "F2" => KeyCode::F2,
        "Esc" => KeyCode::Escape,
        "]" => KeyCode::BracketRight,
        "[" => KeyCode::BracketLeft,
        "U" => KeyCode::KeyU,
        "I" => KeyCode::KeyI,
        "Minus" => KeyCode::Minus,
        "Equal" => KeyCode::Equal,
        "C" => KeyCode::KeyC,
        _ => return None,
    })
}

impl UiAction {
    fn parse(text: &str) -> UiAction {
        if let Some(key) = text.strip_prefix("key:") {
            return UiAction::Key(key_code(key));
        }
        let (name, arg) = text.split_once(':').unwrap_or((text, ""));
        if TRAITS.device_test_actions {
            if let Some(device) = DeviceAction::parse(name, arg) {
                return UiAction::Device(device);
            }
        }
        match name {
            "ctx" => UiAction::ContextMenu(pair(arg)),
            // copy:<time 0/1>,<camera 0/1>
            "copy" => {
                let flags: Vec<&str> = arg.split(',').collect();
                UiAction::CopyLink {
                    with_time: flags.first() == Some(&"1"),
                    with_camera: flags.get(1) == Some(&"1"),
                }
            }
            "copyapp" => UiAction::CopyAppLink,
            "link" => UiAction::Link(arg.to_owned()),
            "drop" => UiAction::DropHover(arg == "1"),
            "random" => UiAction::Random(match arg {
                "cancel" => RandomAction::Cancel,
                "reroll" => RandomAction::Reroll,
                _ => RandomAction::Play,
            }),
            "open" => UiAction::OpenBox,
            "close" => UiAction::CloseBox,
            "tab" => UiAction::MapsTab(arg == "maps"),
            "text" => UiAction::OpenText(arg.to_owned()),
            "submit" => UiAction::Submit,
            "settings" => UiAction::Settings {
                open: !arg.is_empty(),
                tab: Tab::of(arg),
            },
            "popover" => UiAction::Popover(match arg {
                "speed" => Some(Popover::Speed),
                "volume" => Some(Popover::Volume),
                _ => None,
            }),
            "picker" if arg != "dismiss" => UiAction::PickerOpen(arg != "0"),
            "move" => UiAction::MoveCursor(pair(arg)),
            // wheel:<x>,<y>,<lines> in points; lines > 0: the wheel up
            "wheel" => {
                let v: Vec<f64> = numbers(arg);
                UiAction::Wheel((v.len() == 3).then(|| [v[0], v[1], v[2]]))
            }
            "play" | "pause" => UiAction::TogglePlay,
            "seek" => UiAction::Seek(arg.parse().unwrap_or(0.0)),
            "pass" => UiAction::PassThrough(arg == "1"),
            // notes:cut|pass|zen
            "notes" => UiAction::Notes(arg.parse().unwrap_or_default()),
            // section:<tab>,<heading>
            "section" => UiAction::Section(
                arg.split_once(',')
                    .map(|(tab, heading)| (Tab::of(tab), heading.to_owned())),
            ),
            "pov" => UiAction::Pov(arg == "1"),
            "set" => UiAction::Set(arg.split_once('=').map(|(key, value)| {
                (
                    key.to_owned(),
                    bsr_shell_core::json::parse(value).unwrap_or_else(|_| Json::str(value)),
                )
            })),
            "uishot" => UiAction::UiShot(home_path(arg)),
            // ree:inner:settings|reesabers | ree:browse | ree:setup | ree:group:<list>:<index>
            "ree" => UiAction::ReeSabers(arg.parse().ok()),
            // The map view: lb:0|1, score:<id>, back, step:<box>,<dir>, bm:<dir>, precision:n,d,n,d, prefetch:<id>
            "lb" => UiAction::LeaderboardOpen(arg != "0"),
            "score" => UiAction::Score(arg.to_owned()),
            "back" => UiAction::BackToPreview,
            "step" => {
                let v: Vec<i32> = numbers(arg);
                UiAction::MapViewStep((v.len() == 2).then(|| (v[0].max(0) as usize, v[1])))
            }
            "bm" => UiAction::Bookmark(arg.parse().unwrap_or(1)),
            "precision" => {
                let v: Vec<u32> = numbers(arg);
                UiAction::Precision((v.len() == 4).then(|| [[v[0], v[1]], [v[2], v[3]]]))
            }
            "prefetch" => UiAction::Prefetch(arg.to_owned()),
            "glassbench" => UiAction::GlassBench,
            "dialog" => UiAction::Dialog(DialogButton::parse(arg)),
            "seekslow" => UiAction::SeekBeforeSlow,
            "lbpick" => UiAction::LeaderboardPick(arg.parse().unwrap_or(0)),
            // mapsrc:1 = My maps
            "mapsrc" => UiAction::MapsLocal(arg == "1"),
            "wip" => UiAction::MapsWip(arg == "1"),
            "filter" => UiAction::MapsFilter(arg.to_owned()),
            "mymap" => UiAction::MyMap(arg.parse().unwrap_or(0)),
            // The playlist: plpicker ("Add to playlist" for the playing load), plstep:<1|-1>, plinfo (its info form)
            "plpicker" => UiAction::PlaylistPicker,
            "plstep" => UiAction::PlaylistStep(arg.parse().unwrap_or(1)),
            "plinfo" => UiAction::PlaylistInfo,
            // the live chat: live:type:<text>, live:send, live:tab:<chat|queue|about>, live:mod, live:picker, live:vote:<n>,
            // live:actions:<n>, live:user:<n>, live:close, live:reply:<n>, live:pick:<n>, live:poll, live:command,
            // live:about, live:board, live:up
            "live" => UiAction::Live(arg.parse().ok()),
            // Key presses the app sends to its own X11 window, delivered by winit as real ones (xkey:ctrl+v, ...).
            "xkey" if TRAITS.x11_key_injection => UiAction::X11Keys(arg.to_owned()),
            "window" => UiAction::Window(match arg {
                "min" => WindowChange::Minimize,
                "restore" => WindowChange::Restore,
                "hide" => WindowChange::Hide,
                "show" => WindowChange::Show,
                other => WindowChange::Unknown(other.to_owned()),
            }),
            "exit" => UiAction::Exit,
            _ => UiAction::Unknown,
        }
    }
}

impl DeviceAction {
    /// touch:<start|move|cancel|end>,<id>,<x>,<y>; tap:<x>,<y>; drag:<x1>,<y1>,<x2>,<y2>,<secs>;
    /// pinch:<cx>,<cy>,<from>,<to>,<secs>; type:<text> (\b: backspace); orient:<portrait|landscape|any>;
    /// picker:dismiss; memwarn; openurl:<link>.
    fn parse(name: &str, arg: &str) -> Option<DeviceAction> {
        let n: Vec<f64> = numbers(arg);
        Some(match name {
            "touch" => {
                let parts: Vec<&str> = arg.split(',').collect();
                let phase = match parts.first().copied() {
                    Some("start") => TouchPhase::Started,
                    Some("move") => TouchPhase::Moved,
                    Some("cancel") => TouchPhase::Cancelled,
                    _ => TouchPhase::Ended,
                };
                let finger: Vec<f64> = parts
                    .iter()
                    .skip(1)
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                DeviceAction::Touch {
                    phase,
                    finger: (finger.len() == 3).then(|| (finger[0] as u64, finger[1], finger[2])),
                }
            }
            "tap" if n.len() == 2 => DeviceAction::Tap { x: n[0], y: n[1] },
            "drag" if n.len() == 5 => DeviceAction::Drag {
                from: (n[0], n[1]),
                to: (n[2], n[3]),
                seconds: n[4],
            },
            "pinch" if n.len() == 5 => DeviceAction::Pinch {
                center: (n[0], n[1]),
                from: n[2],
                to: n[3],
                seconds: n[4],
            },
            "type" => DeviceAction::Type(arg.replace("\\b", "\u{8}")),
            "orient" => DeviceAction::Orient(arg.to_owned()),
            "picker" if arg == "dismiss" => DeviceAction::DismissPicker,
            "memwarn" => DeviceAction::MemoryWarning,
            "openurl" => DeviceAction::OpenOwnLink(arg.to_owned()),
            _ => return None,
        })
    }
}

impl DialogButton {
    fn parse(name: &str) -> DialogButton {
        let file = match name {
            "StartReplays" => FileDialog::StartReplays,
            "StartMaps" => FileDialog::StartMaps,
            "OpenReplays" => FileDialog::OpenReplays,
            "ImportSettings" => FileDialog::ImportSettings,
            "ExportSettings" => FileDialog::ExportSettings,
            "ImportHsv" => FileDialog::ImportHsv,
            "OpenPlaylist" => FileDialog::OpenPlaylist,
            "HitSound" => FileDialog::HitSound,
            "EmoteImage" => FileDialog::EmoteImage,
            "CustomSaber" => FileDialog::CustomSaber,
            "CustomNote" => FileDialog::CustomNote,
            "CustomWall" => FileDialog::CustomWall,
            "ReesaberPreset" => FileDialog::ReesaberPreset,
            "Folder" => return DialogButton::MapsFolder,
            "ExportHsv" => return DialogButton::HsvExport,
            other => return DialogButton::Unknown(other.to_owned()),
        };
        DialogButton::File(file)
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceAction, ScriptStep, UiAction};
    use crate::platform::TRAITS;

    fn action(text: &str) -> UiAction {
        ScriptStep::parse(0.0, text.to_owned()).action
    }

    #[test]
    fn picker_steps() {
        assert!(matches!(action("picker:1"), UiAction::PickerOpen(true)));
        assert!(matches!(action("picker:0"), UiAction::PickerOpen(false)));
        let dismiss = action("picker:dismiss");
        if TRAITS.device_test_actions {
            assert!(matches!(
                dismiss,
                UiAction::Device(DeviceAction::DismissPicker)
            ));
        } else {
            assert!(matches!(dismiss, UiAction::Unknown));
        }
    }

    #[test]
    fn playlist_steps() {
        assert!(matches!(action("plpicker"), UiAction::PlaylistPicker));
        assert!(matches!(action("plstep:-1"), UiAction::PlaylistStep(-1)));
        assert!(matches!(action("plstep:1"), UiAction::PlaylistStep(1)));
        assert!(matches!(action("plinfo"), UiAction::PlaylistInfo));
    }
}
