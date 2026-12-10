use crate::preset::{self, PresetFile};
use bsr_ext as ext;
use bsr_format::beatmap::ColorType;
use bsr_game::GameplayType;
use glam::{Mat4, Quat, Vec3};

pub const EYE: Vec3 = Vec3::new(0.0, 1.5, 0.0);
const HAND_POSITION: Vec3 = Vec3::new(0.25, 1.1, 0.35);
/// The portal's Ree-Blizzard-HD cover: the blade up and away to the right.
const HAND_YAW: f32 = 48.94;
const HAND_PITCH: f32 = 17.85;
const HEADSET_YAW: f32 = 145.0;
/// ReeSabers' editor swing (SaberPreviewController, the web editor's SwingPreviewDriver): the saber
/// 0.2 m out from a pivot that turns about x on a sine; each pass through level counts as a perfect
/// cut. The editor's is 230 degrees end to end, the portal's 120.
const SWING_ARM: f32 = 0.2;
const SWING_AMPLITUDE: f64 = 60.0;
/// The right hand's pivot, at the wrist.
const SWING_PIVOT: Vec3 = Vec3::new(0.25, 1.3, 0.1);
const NOTES_CENTER: Vec3 = Vec3::new(0.0, 1.0, 1.0);
const NOTE_SPACING: f32 = 0.75;
/// NotePreviewGroup: a chain is its head and four links (the last the tail), 0.2 m apart along the
/// cut direction.
const CHAIN_LINKS: u32 = 4;
const CHAIN_LINK_SPACING: f32 = 0.2;
const CHAIN_HEAD_Y: f32 = 0.3;
/// RiddenNote.CutAngle of a down cut (and a dot's and a bomb's).
const CUT_ANGLE_DOWN: f32 = 270.0;
/// The lane and row a ridden note reports (NotePreviewGroup's).
const PREVIEW_LANE: i32 = 1;
const PREVIEW_ROW: i32 = 0;
/// BombNoteHD's _SimpleColor, gamma.
const BOMB_COLOR: f32 = 0.250_980_4;
/// The synthetic map's notes are this far into the song, past every frame the preview steps
/// through: their spawn flashes never show.
const NOTE_BEAT: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Hand,
    Headset,
    /// The module keeps PlatformRoot at the origin: the camera orbits it instead.
    Platform,
    Notes {
        arrow: bool,
        dot: bool,
        chain: bool,
    },
    Bomb,
}

impl Kind {
    pub fn of(file: &PresetFile) -> Kind {
        use preset::*;
        match file.main {
            SABER | CONTROLLER | MENU_POINTER | MENU_LASER | MENU_CURSOR => Kind::Hand,
            PLATFORM => Kind::Platform,
            HEADSET => Kind::Headset,
            BOMB => Kind::Bomb,
            _ => {
                let fills = |roots: &[i64]| file.filled.iter().any(|r| roots.contains(r));
                let (arrow, dot, chain) = (
                    fills(&[NOTE_BODY, NOTE_ARROW]),
                    fills(&[NOTE_BODY, NOTE_DOT]),
                    fills(&[CHAIN_HEAD_BODY, CHAIN_LINK, CHAIN_TAIL]),
                );
                Kind::Notes {
                    arrow: arrow || !(dot || chain),
                    dot,
                    chain,
                }
            }
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Hand => "hand",
            Kind::Headset => "headset",
            Kind::Platform => "platform",
            Kind::Notes { .. } => "notes",
            Kind::Bomb => "bomb",
        }
    }

    pub fn slot(self, hand: u8) -> ext::Slot {
        use ext::category::*;
        let (category, hand) = match self {
            Kind::Hand => (SABERS, hand),
            Kind::Headset => (HEADSET, 0),
            Kind::Platform => (PLATFORM, 0),
            Kind::Notes { .. } => (NOTES, hand),
            Kind::Bomb => (BOMBS, 0),
        };
        ext::Slot {
            category,
            hand,
            index: 0,
        }
    }

    pub fn elevation(self) -> f32 {
        match self {
            Kind::Platform => 30.0,
            _ => 12.0,
        }
    }

    fn uses_notes(self) -> bool {
        matches!(self, Kind::Notes { .. } | Kind::Bomb)
    }
}

struct Placed {
    index: u32,
    kind: u8,
    flags: u8,
    gameplay: GameplayType,
    cut_direction: i32,
    world: Mat4,
}

pub struct Scene {
    pub kind: Kind,
    hand: usize,
    color: [f32; 4],
    base: (Vec3, Quat),
    notes: Vec<Placed>,
    pub level: Option<bsr_game::Level>,
    step: f32,
    axis: Vec3,
    rate: f32,
    start: u32,
    zero: u32,
    swing: Option<Swing>,
}

#[derive(Clone, Copy)]
pub struct Swing {
    pub pivot: Vec3,
    pub reach: f32,
    period: u32,
    zero: u32,
    hold: u32,
}

impl Swing {
    /// About x: blade up at `zero`, down half a period later, held still through `hold`.
    pub fn angle(&self, k: u32) -> f32 {
        let phase = (k.max(self.hold) as f64 - self.zero as f64) / self.period as f64;
        (-SWING_AMPLITUDE.to_radians() * (std::f64::consts::TAU * phase).cos()) as f32
    }

    pub fn amplitude(&self) -> f32 {
        SWING_AMPLITUDE.to_radians() as f32
    }
}

impl Scene {
    pub fn new(kind: Kind, hand: usize, scheme: [[f32; 4]; 2], step: f32) -> Result<Scene, String> {
        let mirror = if hand == 0 {
            Vec3::new(-1.0, 1.0, 1.0)
        } else {
            Vec3::ONE
        };
        let side = if hand == 0 { -1.0 } else { 1.0 };
        let base = match kind {
            Kind::Hand => (
                HAND_POSITION * mirror,
                Quat::from_rotation_y((side * HAND_YAW).to_radians())
                    * Quat::from_rotation_x(-HAND_PITCH.to_radians()),
            ),
            Kind::Headset => (EYE, Quat::from_rotation_y(HEADSET_YAW.to_radians())),
            _ => (EYE, Quat::IDENTITY),
        };
        let (notes, level) = if kind.uses_notes() {
            row(kind, hand)?
        } else {
            (Vec::new(), None)
        };
        Ok(Scene {
            kind,
            hand,
            color: scheme[hand],
            base,
            notes,
            level,
            step,
            axis: Vec3::ZERO,
            rate: 0.0,
            start: 0,
            zero: 0,
            swing: None,
        })
    }

    pub fn reference_point(&self) -> Vec3 {
        match self.kind {
            Kind::Hand => self.base.0 + self.base.1 * Vec3::new(0.0, 0.0, 0.4),
            Kind::Headset => self.base.0,
            Kind::Platform => Vec3::new(0.0, 0.5, 0.0),
            Kind::Notes { .. } | Kind::Bomb => NOTES_CENTER,
        }
    }

    pub fn set_turn(&mut self, axis: Vec3, rate: f32, start: u32, zero: u32) {
        (self.axis, self.rate, self.start, self.zero) = (axis, rate, start, zero);
    }

    /// One down and up swing every `period` steps, the blade up at `zero`; still through `hold`,
    /// which `zero` is whole periods after.
    pub fn set_swing(&mut self, period: u32, zero: u32, hold: u32) -> Swing {
        let side = if self.hand == 0 { -1.0 } else { 1.0 };
        let swing = Swing {
            pivot: SWING_PIVOT * Vec3::new(side, 1.0, 1.0),
            reach: SWING_ARM + 1.0,
            period,
            zero,
            hold,
        };
        self.swing = Some(swing);
        swing
    }

    /// The steps through `last` that first reach a pass through level.
    pub fn cut_steps(&self, last: u32) -> Vec<u32> {
        let Some(s) = self.swing else {
            return Vec::new();
        };
        let half = s.period as f64 * 0.5;
        let first = s.zero as f64 + half * 0.5;
        let skip = (first / half).floor();
        (0..)
            .map(|n| (first + half * (n as f64 - skip)).ceil() as u32)
            .take_while(|&k| k <= last)
            .filter(|&k| k > s.hold)
            .collect()
    }

    fn angle(&self, k: u32) -> f32 {
        if k <= self.start {
            return 0.0;
        }
        (self.rate * (k as f64 - self.zero as f64) as f32) % std::f32::consts::TAU
    }

    fn turn(&self, k: u32) -> Mat4 {
        Mat4::from_translation(self.axis)
            * Mat4::from_rotation_y(self.angle(k))
            * Mat4::from_translation(-self.axis)
    }

    pub fn orbit(&self, camera: bsr_engine::Camera, k: u32) -> bsr_engine::Camera {
        if self.kind != Kind::Platform {
            return camera;
        }
        let back = Quat::from_rotation_y(-self.angle(k));
        bsr_engine::Camera {
            position: self.axis + back * (camera.position - self.axis),
            rotation: back * camera.rotation,
            ..camera
        }
    }

    fn pose(&self, k: u32) -> ext::Pose {
        if let Some(s) = &self.swing {
            let q = Quat::from_rotation_x(s.angle(k));
            return ext::Pose {
                position: (s.pivot + q * Vec3::new(0.0, 0.0, SWING_ARM)).to_array(),
                rotation: q.to_array(),
            };
        }
        let q = Quat::from_rotation_y(self.angle(k));
        let position = self.axis + q * (self.base.0 - self.axis);
        ext::Pose {
            position: position.to_array(),
            rotation: (q * self.base.1).normalize().to_array(),
        }
    }

    pub fn input(&self, k: u32, light_layers: [[f32; 4]; 4]) -> ext::FrameInput {
        let t = k as f32 * self.step;
        let mut hands = [ext::Hand::default(); 2];
        let mut head = ext::Pose {
            position: EYE.to_array(),
            rotation: [0.0, 0.0, 0.0, 1.0],
        };
        let holds = |j: u32| {
            let mut poses = [ext::Pose::default(); 2];
            if self.kind == Kind::Hand {
                poses[self.hand] = self.pose(j);
            }
            poses
        };
        match self.kind {
            Kind::Hand => {
                hands[self.hand] = ext::Hand {
                    pose: self.pose(k),
                    color: self.color,
                    visible: true,
                    closest_note_time: f32::MAX,
                }
            }
            Kind::Headset => head = self.pose(k),
            _ => {}
        }
        let turn = self.turn(k);
        let notes = self
            .notes
            .iter()
            .map(|p| {
                let bomb = p.gameplay == GameplayType::Bomb;
                let c = if bomb {
                    [BOMB_COLOR, BOMB_COLOR, BOMB_COLOR, 1.0]
                } else {
                    self.color
                };
                ext::NoteInstance {
                    id: p.index,
                    kind: p.kind,
                    color: if bomb { 0 } else { self.hand as u8 },
                    flags: p.flags,
                    lane: PREVIEW_LANE,
                    row: PREVIEW_ROW,
                    hit_time: t,
                    cut_angle: CUT_ANGLE_DOWN,
                    world: affine(turn * p.world),
                    rgba: [linear(c[0]), linear(c[1]), linear(c[2]), 1.0],
                    body_cutout: 0.0,
                    body_noise: [0.0; 3],
                    arrow_cutout: 0.0,
                    arrow_noise: [0.0; 3],
                }
            })
            .collect();
        ext::FrameInput {
            song_time: t,
            hands,
            head,
            history: (1..=ext::HISTORY_FRAMES as u32)
                .take_while(|&j| j <= k)
                .map(|j| holds(k - j))
                .collect(),
            light_layers,
            notes,
            ..Default::default()
        }
    }

    pub fn frame_state(&self, k: u32) -> bsr_game::FrameState {
        let turn = self.turn(k);
        let color = if self.hand == 0 {
            ColorType::A
        } else {
            ColorType::B
        };
        let notes = self
            .notes
            .iter()
            .map(|p| {
                let world = turn * p.world;
                let (_, rotation, position) = world.to_scale_rotation_translation();
                bsr_game::NoteState {
                    note: p.index,
                    gameplay: p.gameplay,
                    color: if p.gameplay == GameplayType::Bomb {
                        ColorType::None
                    } else {
                        color
                    },
                    cut_direction: p.cut_direction,
                    phase: bsr_game::NotePhase::Jump,
                    visible: true,
                    jump_progress: 0.5,
                    position,
                    rotation,
                    world,
                    ..Default::default()
                }
            })
            .collect();
        bsr_game::FrameState {
            song_time: k as f32 * self.step,
            head: bsr_game::Pose {
                position: EYE,
                rotation: Quat::IDENTITY,
            },
            notes,
            ..Default::default()
        }
    }
}

fn row(kind: Kind, hand: usize) -> Result<(Vec<Placed>, Option<bsr_game::Level>), String> {
    let c = hand;
    let beatmap = format!(
        r#"{{"version":"3.3.0",
        "colorNotes":[{{"b":{b},"x":1,"y":0,"c":{c},"d":1}},{{"b":{b},"x":2,"y":0,"c":{c},"d":8}},{{"b":{b},"x":3,"y":2,"c":{c},"d":1}}],
        "bombNotes":[{{"b":{b},"x":0,"y":0}}],"obstacles":[],"sliders":[],
        "burstSliders":[{{"b":{b},"x":3,"y":2,"c":{c},"d":1,"tb":{tb},"tx":3,"ty":0,"sc":{sc},"s":1}}],
        "basicBeatmapEvents":[]}}"#,
        b = NOTE_BEAT,
        tb = NOTE_BEAT + 0.5,
        sc = CHAIN_LINKS + 1,
    );
    let info = r#"{"_version":"2.0.0","_songName":"preview","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Expert","_difficultyRank":7,"_beatmapFilename":"Expert.dat","_noteJumpMovementSpeed":16,
        "_noteJumpStartBeatOffset":0}]}]}"#;
    let entry = |name: &str, data: &str| bsr_format::zip::ZipEntry {
        name: name.into(),
        data: data.as_bytes().to_vec(),
        crc_ok: true,
    };
    let files = bsr_format::package::MapFiles::from_entries(vec![
        entry("Info.dat", info),
        entry("Expert.dat", &beatmap),
    ]);
    let map = files
        .load("Standard", "Expert")
        .map_err(|e| format!("preview level: {e:?}"))?
        .ok_or("preview level: incomplete")?;
    let replay = bsr_game::replay::preview::replay(&map, "Standard");
    let level = bsr_game::Level::new(
        &map,
        &replay,
        &bsr_game::Options {
            preview: true,
            ..Default::default()
        },
    );
    let find = |f: &dyn Fn(&bsr_game::NoteDef) -> bool| {
        level
            .notes
            .iter()
            .position(f)
            .map(|i| i as u32)
            .ok_or("preview level: a note is missing")
    };
    let at = |p: Vec3| Mat4::from_translation(NOTES_CENTER + p);
    let mut placed = Vec::new();
    match kind {
        Kind::Bomb => {
            let index = find(&|n| n.gameplay == GameplayType::Bomb)?;
            placed.push(Placed {
                index,
                kind: ext::note_kind::BOMB,
                flags: 0,
                gameplay: GameplayType::Bomb,
                cut_direction: 0,
                world: at(Vec3::ZERO),
            });
        }
        Kind::Notes { arrow, dot, chain } => {
            let count = [arrow, dot, chain].iter().filter(|&&s| s).count();
            let mut x = -(count as f32 - 1.0) * 0.5 * NOTE_SPACING;
            if arrow {
                let index = find(&|n| n.gameplay == GameplayType::Normal && n.cut_direction == 1)?;
                placed.push(Placed {
                    index,
                    kind: ext::note_kind::NOTE,
                    flags: 0,
                    gameplay: GameplayType::Normal,
                    cut_direction: 1,
                    world: at(Vec3::new(x, 0.0, 0.0)),
                });
                x += NOTE_SPACING;
            }
            if dot {
                let index = find(&|n| n.gameplay == GameplayType::Normal && n.cut_direction == 8)?;
                placed.push(Placed {
                    index,
                    kind: ext::note_kind::NOTE,
                    flags: ext::note_flag::DOT,
                    gameplay: GameplayType::Normal,
                    cut_direction: 8,
                    world: at(Vec3::new(x, 0.0, 0.0)),
                });
                x += NOTE_SPACING;
            }
            if chain {
                let head = find(&|n| n.gameplay == GameplayType::BurstSliderHead)?;
                placed.push(Placed {
                    index: head,
                    kind: ext::note_kind::CHAIN_HEAD,
                    flags: 0,
                    gameplay: GameplayType::BurstSliderHead,
                    cut_direction: 1,
                    world: at(Vec3::new(x, CHAIN_HEAD_Y, 0.0)),
                });
                let mut links: Vec<u32> = (0..level.notes.len() as u32)
                    .filter(|&i| {
                        level.notes[i as usize].gameplay == GameplayType::BurstSliderElement
                    })
                    .collect();
                links.sort_by_key(|&i| level.notes[i as usize].slice_index);
                if links.len() != CHAIN_LINKS as usize {
                    return Err(format!(
                        "preview level: {} chain links, not {CHAIN_LINKS}",
                        links.len()
                    ));
                }
                for (k, &index) in links.iter().enumerate() {
                    let last = k + 1 == links.len();
                    let y = CHAIN_HEAD_Y - CHAIN_LINK_SPACING * (k + 1) as f32;
                    let flags = if last { ext::note_flag::LAST_LINK } else { 0 };
                    placed.push(Placed {
                        index,
                        kind: ext::note_kind::CHAIN_LINK,
                        flags,
                        gameplay: GameplayType::BurstSliderElement,
                        cut_direction: 1,
                        world: at(Vec3::new(x, y, 0.0)),
                    });
                }
            }
        }
        _ => {}
    }
    Ok((placed, Some(level)))
}

fn affine(m: Mat4) -> [f32; 12] {
    let c = |v: glam::Vec4| [v.x, v.y, v.z];
    let [a, b, d, e] = [c(m.x_axis), c(m.y_axis), c(m.z_axis), c(m.w_axis)];
    [
        a[0], a[1], a[2], b[0], b[1], b[2], d[0], d[1], d[2], e[0], e[1], e[2],
    ]
}

pub fn linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blade(p: &ext::Pose) -> Vec3 {
        Quat::from_array(p.rotation) * Vec3::Z
    }

    #[test]
    fn swing_starts_up_loops_and_cuts_at_level() {
        let mut scene = Scene::new(Kind::Hand, 1, [[1.0; 4]; 2], 0.01).expect("scene");
        let (period, hold) = (180, 30);
        let zero = hold + 2 * period;
        let swing = scene.set_swing(period, zero, hold);
        let up = blade(&scene.pose(zero));
        assert!(up.y > 0.8 && up.z > 0.0, "up and forward: {up}");
        let down = blade(&scene.pose(zero + period / 2));
        assert!(down.y < -0.8 && down.z > 0.0, "down and forward: {down}");
        assert_eq!(scene.pose(0), scene.pose(hold));
        for k in [hold, 47, zero, zero + 45] {
            let (a, b) = (scene.pose(k), scene.pose(k + period));
            assert!(
                Vec3::from(a.position).distance(Vec3::from(b.position)) < 1e-5,
                "step {k}"
            );
        }
        let at = Vec3::from(scene.pose(zero).position);
        assert!((at.distance(swing.pivot) - SWING_ARM).abs() < 1e-5);
        let cuts = scene.cut_steps(zero + period);
        assert_eq!(cuts.len(), 6, "{cuts:?}");
        for k in cuts {
            let (before, now) = (blade(&scene.pose(k - 1)), blade(&scene.pose(k)));
            assert!(
                (before.y * now.y <= 0.0 || now.y.abs() < 1e-6) && now.z > 0.0,
                "step {k}: {before} -> {now}"
            );
        }
    }
}
