//! The inspection of a play: how its cuts met the notes, drawn into the scene and handed to the page,
//! with plain markers for the sabers and the head, other recordings beside it and a free
//! orthographic view.

mod draw;
mod options;
mod report;

use bsr_engine::objects::hidden;
use bsr_engine::side_views::FreeView;
use bsr_format::bsor;
use bsr_game::inspect::{check_cuts, CutReport};
use bsr_game::replay::{Pose, ReplayTrack};
use bsr_game::{Tracked, ViewOptions};
use glam::{Mat4, Vec3};
use serde_json::json;

use crate::camera::CameraMode;
use crate::session::Session;
use crate::{to_err, Error, Player};
use options::{Follow, FreeOptions, InspectOptions, Markers};

/// Another recording of the play, or another player's, shown beside it.
struct Ghost {
    track: ReplayTrack,
    /// sRGB.
    color: [f32; 3],
    /// Seconds added to the play's time.
    offset: f32,
    shown: bool,
}

#[derive(Default)]
pub(crate) struct Inspection {
    options: InspectOptions,
    free: Option<FreeOptions>,
    ghosts: Vec<Ghost>,
    /// The picked cut's index in the replay's note events.
    picked: Option<u32>,
}

impl Inspection {
    /// The objects its markers stand in for.
    pub(crate) fn hidden(&self) -> u32 {
        if self.options.on && self.options.markers != Markers::Models {
            hidden::SABERS | hidden::HEADSET
        } else {
            0
        }
    }
}

const MAX_GHOSTS: usize = 8;

#[derive(Clone, Copy)]
struct Body {
    head: Pose,
    hands: [Pose; 2],
}

impl Body {
    fn at(track: &ReplayTrack, time: f32) -> Option<Body> {
        Some(Body {
            head: track.pose_at(time, Tracked::Head)?,
            hands: [
                track.pose_at(time, Tracked::Left)?,
                track.pose_at(time, Tracked::Right)?,
            ],
        })
    }
}

fn blade_tip(pose: Pose) -> Vec3 {
    pose.position + pose.rotation * Vec3::Z
}

impl Player {
    /// JSON of [`InspectOptions`]; "null" ends the inspection.
    pub fn set_inspection(&mut self, json: &str) -> Result<(), Error> {
        self.inspect.options = InspectOptions::parse(json).map_err(to_err)?;
        self.apply_hidden_objects();
        if !self.inspect.options.on {
            self.renderer.overlay.strokes.clear();
        }
        Ok(())
    }

    /// JSON of [`FreeOptions`]; "null" goes back to the camera.
    pub fn set_free_view(&mut self, json: &str) -> Result<(), Error> {
        self.inspect.free = FreeOptions::parse(json).map_err(to_err)?;
        if self.inspect.free.is_none() {
            self.renderer.side_views.free = None;
            if !self.inspect.options.on {
                self.renderer.overlay.strokes.clear();
            }
        }
        Ok(())
    }

    /// The cuts against the notes' boxes, as JSON; None while the replay is still on its way.
    pub fn inspect_cuts(&mut self) -> Option<String> {
        if self.preview.is_some() {
            return None;
        }
        let session = self.session.as_deref_mut()?;
        if !session.game.level().replay.frames_complete() {
            return None;
        }
        if session.cut_report.is_none() {
            session.game.place_notes(None);
            session.game.set_view(ViewOptions::default());
            session
                .replay
                .repeated_frames
                .clone_from(&self.incoming.reader.repeated);
            session.cut_report = Some(check_cuts(session.game.level(), &session.replay));
            session.game.set_view(self.view);
        }
        let report = session.cut_report.as_ref()?;
        Some(report::cuts_json(session.game.level(), report).to_string())
    }

    /// A cut by its index in the replay's note events: its figure stays. Negative: none.
    pub fn inspect_pick(&mut self, event: i32) {
        self.inspect.picked = u32::try_from(event).ok();
    }

    /// `bsor`: the other recording; `color`: sRGB. Returns its index.
    pub fn add_ghost(&mut self, bsor: &[u8], color: [f32; 3], offset: f32) -> Result<u32, Error> {
        if self.inspect.ghosts.len() >= MAX_GHOSTS {
            return Err(Error::new("too many recordings to compare"));
        }
        let replay = bsor::decode(bsor).map_err(to_err)?;
        if replay.frames.is_empty() {
            return Err(Error::new("the recording has no motion"));
        }
        self.inspect.ghosts.push(Ghost {
            track: ReplayTrack::new(&replay),
            color: color.map(|c| {
                if c.is_finite() {
                    c.clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }),
            offset: if offset.is_finite() { offset } else { 0.0 },
            shown: true,
        });
        Ok(self.inspect.ghosts.len() as u32 - 1)
    }

    pub fn set_ghost(&mut self, index: u32, shown: bool, offset: f32) {
        if let Some(ghost) = self.inspect.ghosts.get_mut(index as usize) {
            ghost.shown = shown;
            if offset.is_finite() {
                ghost.offset = offset;
            }
        }
    }

    pub fn clear_ghosts(&mut self) {
        self.inspect.ghosts.clear();
    }

    /// How far the other recording is from the play over the song: per part of `parts` the largest
    /// [seconds, left tip, right tip, head] (millimetres), at the time of the largest of them.
    pub fn ghost_distances(&self, index: u32, parts: u32) -> Vec<f32> {
        let (Some(session), Some(ghost)) = (&self.session, self.inspect.ghosts.get(index as usize))
        else {
            return Vec::new();
        };
        report::distances(
            &session.game.level().replay,
            &ghost.track,
            ghost.offset,
            parts.clamp(1, 20_000) as usize,
        )
    }

    /// The motion at the drawn time, as JSON.
    pub fn inspect_motion(&self) -> String {
        let Some(session) = self.session.as_ref().filter(|_| self.preview.is_none()) else {
            return "null".into();
        };
        report::motion_json(
            &session.game.level().replay,
            session.frame.song_time,
            &self.inspect.ghosts,
        )
        .to_string()
    }

    /// The song time of the recorded frame `steps` after (or before) the one shown at `time`.
    pub fn step_frame(&self, time: f64, steps: i32) -> f64 {
        let Some(session) = &self.session else {
            return time;
        };
        let times = &session.game.level().replay.times;
        if times.is_empty() {
            return time;
        }
        // a seek rounds: a time a hair before its frame still means that frame
        let shown = times.partition_point(|&t| t as f64 <= time + 1e-4) as i64 - 1;
        let to = (shown + steps as i64).clamp(0, times.len() as i64 - 1);
        times[to as usize] as f64
    }

    pub(crate) fn inspect_frame(&mut self, session: &mut Session) {
        let options = &self.inspect.options;
        let placement = session
            .cut_report
            .as_ref()
            .filter(|_| options.on && options.place_notes)
            .map(|report| report.placement);
        if session.game.notes_placed() != placement.is_some() {
            session.game.place_notes(placement.as_ref());
        }
    }

    pub(crate) fn inspect_draw(&mut self, session: &Session) {
        let on = self.inspect.options.on && self.preview.is_none();
        self.renderer.side_views.free = self
            .inspect
            .free
            .as_ref()
            .map(|free| self.free_view(free, session));
        if !on && self.inspect.free.is_none() && self.renderer.overlay.strokes.is_empty() {
            return;
        }
        let strokes = &mut self.renderer.overlay.strokes;
        strokes.clear();
        let mut scene = draw::Scene {
            out: strokes,
            player: session.frame.player.unwrap_or(Mat4::IDENTITY),
            time: session.frame.song_time,
            colors: [
                draw::lifted(session.object_colors.saber_a),
                draw::lifted(session.object_colors.saber_b),
            ],
        };
        if let Some(view) = &self.renderer.side_views.free {
            if self.inspect.free.as_ref().is_some_and(|free| free.grid) {
                scene.grid(view);
            }
        }
        if !on {
            return;
        }
        let options = &self.inspect.options;
        let track = &session.game.level().replay;
        let first_person =
            self.camera_mode != CameraMode::Free && self.renderer.side_views.free.is_none();
        if options.floor {
            scene.floor();
        }
        if options.boxes {
            let strength = scene.beside_picked(session.cut_report.as_ref(), self.inspect.picked);
            scene.boxes(
                &session.frame,
                session.game.level(),
                &session.replay.info,
                strength,
            );
        }
        if let Some(report) = &session.cut_report {
            scene.cuts(session.game.level(), report, options, self.inspect.picked);
        }
        scene.paths(track, 0.0, options, None);
        let body = Body {
            head: session.frame.head,
            hands: [session.frame.left_saber, session.frame.right_saber],
        };
        if options.markers != Markers::Models {
            scene.body(&body, options.markers, None, first_person);
        }
        for ghost in self.inspect.ghosts.iter().filter(|ghost| ghost.shown) {
            let Some(other) = Body::at(&ghost.track, scene.time + ghost.offset) else {
                continue;
            };
            scene.paths(&ghost.track, ghost.offset, options, Some(ghost.color));
            scene.body(&other, Markers::Blades, Some(ghost.color), first_person);
            if options.links {
                scene.links(&body, &other);
            }
        }
    }

    fn free_view(&self, free: &FreeOptions, session: &Session) -> FreeView {
        let frame = &session.frame;
        let player = frame.player.unwrap_or(Mat4::IDENTITY);
        let tips = [frame.left_saber, frame.right_saber].map(blade_tip);
        let picked = || {
            let report = session.cut_report.as_ref()?;
            let cut = report.cuts.get(self.inspect.picked? as usize)?;
            Some(cut.place?.w_axis.truncate())
        };
        let followed = match free.follow {
            Follow::Room => Vec3::ZERO,
            Follow::Head => frame.head.position,
            Follow::Left => tips[0],
            Follow::Right => tips[1],
            Follow::Sabers => (tips[0] + tips[1]) * 0.5,
            Follow::Cut => picked().unwrap_or(Vec3::new(0.0, 1.2, 0.0)),
        };
        FreeView {
            target: player.transform_point3(followed) + Vec3::from_array(free.offset),
            yaw: free.yaw,
            pitch: free.pitch,
            half_height: free.half_height,
            depth: free.depth,
            objects_only: free.objects_only,
        }
    }

    pub(crate) fn apply_hidden_objects(&mut self) {
        let bits = self.hidden_objects | self.inspect.hidden();
        self.renderer.objects.hidden_objects = bits;
        if bits & hidden::SABERS != 0 {
            self.renderer.overlay.trails.clear();
            self.renderer.overlay.trail_style = None;
        }
    }

    /// What the last report said, for tests and the page's diagnostics.
    pub fn cut_report(&self) -> Option<&CutReport> {
        self.session.as_ref()?.cut_report.as_ref()
    }

    /// The scene's inspection strokes of the last frame.
    pub fn inspect_strokes(&self) -> &[bsr_engine::overlay::Stroke] {
        &self.renderer.overlay.strokes
    }
}

pub(crate) fn millimetres(v: f32) -> serde_json::Value {
    json!((v * 10_000.0).round() / 10.0)
}
