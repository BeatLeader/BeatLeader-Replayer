mod characteristics;
mod raster;
mod svg;

use std::collections::HashMap;
use std::str::FromStr;

use raster::rasterize;
use svg::{parse_icons, Element};

const SOURCE: &str = include_str!("../../../../../shared/icons.json");

macro_rules! icon_names {
    ($($variant:ident => $name:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Icon {
            $($variant,)*
        }

        impl Icon {
            pub const ALL: &[Icon] = &[$(Icon::$variant,)*];

            pub fn name(self) -> &'static str {
                match self {
                    $(Icon::$variant => $name,)*
                }
            }
        }
    };
}

icon_names! {
    Play => "play",
    Pause => "pause",
    Expand => "expand",
    StepForward => "step-forward",
    StepBackward => "step-backward",
    ForwardFast => "forward-fast",
    GaugeSimple => "gauge-simple",
    VolumeUp => "volume-up",
    VolumeDown => "volume-down",
    VolumeMute => "volume-mute",
    Eye => "eye",
    EyeSlash => "eye-slash",
    Bookmark => "bookmark",
    Map => "map",
    Robot => "robot",
    Repeat => "repeat",
    Video => "video",
    Film => "film",
    ArrowLeft => "arrow-left",
    ArrowUp => "arrow-up",
    ArrowRight => "arrow-right",
    ArrowPointer => "arrow-pointer",
    Keyboard => "keyboard",
    Times => "times",
    Xmark => "xmark",
    InfoCircle => "info-circle",
    Graphics => "graphics",
    SlidersH => "sliders-h",
    Music => "music",
    CaretSquareDown => "caret-square-down",
    Clock => "clock",
    Home => "home",
    XmarksLines => "xmarks-lines",
    Environment => "environment",
    Palette => "palette",
    SaberPresets => "saber-presets",
    Lightbulb => "lightbulb",
    LightbulbSlash => "lightbulb-slash",
    Playback => "playback",
    FolderOpen => "folder-open",
    PuzzlePiece => "puzzle-piece",
    VrCardboard => "vr-cardboard",
    CameraRetro => "camera-retro",
    RotateRight => "rotate-right",
    FileExport => "file-export",
    FileImport => "file-import",
    ListUl => "list-ul",
    ChevronRight => "chevron-right",
    ForwardStep => "forward-step",
    BackwardStep => "backward-step",
    Copy => "copy",
    Globe => "globe",
    Lock => "lock",
    SquarePollVertical => "square-poll-vertical",
    Pen => "pen",
    TrashCan => "trash-can",
    GripVertical => "grip-vertical",
    Check => "check",
    Image => "image",
    UserPen => "user-pen",
    CircleCheck => "circle-check",
    Circle => "circle",
    Plus => "plus",
    Hit115 => "115",
    Gear => "gear",
    Gamepad => "gamepad",
    Note => "note",
    Wall => "wall",
    Maximize => "maximize",
    Minimize => "minimize",
    Compress => "compress",
    Link => "link",
    Star => "star",
    Trophy => "trophy",
    User => "user",
    UpRight => "up-right",
    UpRightFromSquare => "up-right-from-square",
    Bomb => "bomb",
    Clapperboard => "clapperboard",
    Scissors => "scissors",
    DrumKick => "drum-kick",
    DrumSnare => "drum-snare",
    Hihat => "hihat",
    DrumToms => "drum-toms",
    Cymbal => "cymbal",
    Drums => "drums",
    Guitar => "guitar",
    Microphone => "microphone",
    Waveform => "waveform",
}

#[derive(Debug)]
pub struct UnknownIcon;

impl FromStr for Icon {
    type Err = UnknownIcon;

    fn from_str(name: &str) -> Result<Icon, UnknownIcon> {
        Icon::ALL
            .iter()
            .copied()
            .find(|icon| icon.name() == name)
            .ok_or(UnknownIcon)
    }
}

pub trait ToIcon {
    fn to_icon(self) -> Option<Icon>;
}

impl ToIcon for Icon {
    fn to_icon(self) -> Option<Icon> {
        Some(self)
    }
}

impl ToIcon for Option<Icon> {
    fn to_icon(self) -> Option<Icon> {
        self
    }
}

impl ToIcon for &str {
    fn to_icon(self) -> Option<Icon> {
        self.parse().ok()
    }
}

pub struct Icons {
    shapes: HashMap<Icon, Vec<Element>>,
    masks: HashMap<(Icon, u32), egui::TextureHandle>,
    characteristics: HashMap<(&'static str, u32), egui::TextureHandle>,
}

impl Icons {
    pub fn new() -> Icons {
        let mut by_name = parse_icons(SOURCE);
        Icons {
            shapes: Icon::ALL
                .iter()
                .filter_map(|icon| Some((*icon, by_name.remove(icon.name())?)))
                .collect(),
            masks: HashMap::new(),
            characteristics: HashMap::new(),
        }
    }

    pub fn texture(&mut self, ctx: &egui::Context, icon: Icon, px: u32) -> Option<egui::TextureId> {
        let key = (icon, px.max(1));
        if let Some(t) = self.masks.get(&key) {
            return Some(t.id());
        }
        let shape = self.shapes.get(&icon)?;
        let alpha = rasterize(shape, key.1 as usize);
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [key.1 as usize, key.1 as usize],
            &alpha
                .iter()
                .flat_map(|a| [255, 255, 255, *a])
                .collect::<Vec<u8>>(),
        );
        let t = ctx.load_texture(
            format!("icon {} {px}", icon.name()),
            image,
            egui::TextureOptions::LINEAR,
        );
        let id = t.id();
        self.masks.insert(key, t);
        Some(id)
    }

    pub fn paint_rotated(
        &mut self,
        ui: &egui::Ui,
        icon: impl ToIcon,
        rect: egui::Rect,
        color: egui::Color32,
        angle: f32,
    ) {
        let Some(icon) = icon.to_icon() else { return };
        if angle.abs() < 1e-4 {
            return self.paint(ui, icon, rect, color);
        }
        let ppp = ui.ctx().pixels_per_point();
        let side = rect.width().min(rect.height());
        let px = (side * ppp).round().max(1.0) as u32;
        let size = px as f32 / ppp;
        if let Some(id) = self.texture(ui.ctx(), icon, px) {
            let mut mesh = egui::Mesh::with_texture(id);
            let r = egui::Rect::from_center_size(rect.center(), egui::vec2(size, size));
            mesh.add_rect_with_uv(
                r,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                color,
            );
            mesh.rotate(egui::emath::Rot2::from_angle(angle), rect.center());
            ui.painter().add(egui::Shape::mesh(mesh));
        }
    }

    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        icon: impl ToIcon,
        rect: egui::Rect,
        color: egui::Color32,
    ) {
        let Some(icon) = icon.to_icon() else { return };
        let ppp = ui.ctx().pixels_per_point();
        let side = rect.width().min(rect.height());
        let px = (side * ppp).round().max(1.0) as u32;
        let size = px as f32 / ppp;
        let min = rect.center() - egui::vec2(size, size) / 2.0;
        let min = egui::pos2((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
        if let Some(id) = self.texture(ui.ctx(), icon, px) {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(
                id,
                egui::Rect::from_min_size(min, egui::vec2(size, size)),
                uv,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::svg::{path_subpaths, Paint};
    use super::*;

    #[test]
    fn every_shared_icon_has_a_variant() {
        let names = parse_icons(SOURCE);
        for name in names.keys() {
            assert!(name.parse::<Icon>().is_ok(), "no Icon for {name}");
        }
        for icon in Icon::ALL {
            assert!(
                names.contains_key(icon.name()),
                "icons.json has no {}",
                icon.name()
            );
        }
    }

    #[test]
    fn reads_shared_icons() {
        let icons = parse_icons(SOURCE);
        for name in [
            "gear",
            "volume-up",
            "volume-down",
            "volume-mute",
            "expand",
            "compress",
            "vr-cardboard",
            "folder-open",
            "note",
            "xmark",
            "map",
            "video",
            "graphics",
            "playback",
        ] {
            let e = icons.get(name).unwrap_or_else(|| panic!("no icon {name}"));
            assert!(
                !e.is_empty() && e.iter().all(|e| !e.subpaths.is_empty()),
                "{name}: {e:?}"
            );
        }
        let play = &icons["play"][0];
        assert!(matches!(play.paint, Paint::Fill { .. }));
        assert_eq!(
            play.subpaths[0],
            vec![[7.0, 4.0], [20.0, 12.0], [7.0, 20.0], [7.0, 4.0]]
        );
        let mask = rasterize(&icons["clock"], 24);
        assert_eq!(mask[12 * 24 + 3], 255, "the ring at x 3");
        assert!(mask[6 * 24 + 12] < 255);
    }

    #[test]
    fn arcs_close() {
        let sp = path_subpaths("M12 15.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z");
        let first = sp[0][0];
        let mid = sp[0][sp[0].len() / 2];
        assert!(
            (first[1] - 15.5).abs() < 1e-4 && (mid[1] - 8.5).abs() < 0.2,
            "{first:?} {mid:?}"
        );
    }
}
