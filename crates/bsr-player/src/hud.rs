use crate::Player;

pub(crate) const HIT_SCORE_RECORD: usize = 48;

pub(crate) fn hud_quads(quads: &[f32]) -> impl Iterator<Item = bsr_engine::overlay::HudQuad> + '_ {
    quads.chunks_exact(28).map(|q| {
        let v = |i: usize| [q[i * 4], q[i * 4 + 1], q[i * 4 + 2], q[i * 4 + 3]];
        bsr_engine::overlay::HudQuad {
            origin: v(0),
            u: v(1),
            v: v(2),
            uv: v(3),
            color: v(4),
            color2: v(5),
            params: v(6),
        }
    })
}

impl Player {
    pub fn score_hud(&self) -> Vec<f32> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let score = &session.score;
        vec![
            score.score as f32,
            score.max_score as f32,
            score.multiplier as f32,
            score.multiplier_progress,
            score.combo as f32,
            score.max_combo as f32,
            score.mistakes as f32,
            score.accuracy(),
            score.energy,
            score.fc_accuracy,
        ]
    }

    pub fn set_hud_atlas(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        self.renderer.overlay.set_atlas(width, height, rgba);
    }

    pub fn set_hud(&mut self, quads: &[f32]) {
        self.renderer.overlay.hud.clear();
        if self.hidden_groups.environment_only {
            return;
        }
        self.renderer.overlay.hud.extend(hud_quads(quads));
    }

    pub fn hit_scores(&mut self, time: f32, window: f32) -> Vec<f32> {
        let Some(session) = &mut self.session else {
            return Vec::new();
        };
        let level = session.game.level();
        let hs = session.hit_scores.get_or_insert_with(|| {
            bsr_game::scoring::hit_scores::HitScores::new(level, &session.replay)
        });
        let mut list = Vec::new();
        hs.in_range(
            level,
            &session.replay,
            time - window.max(0.0),
            time,
            &mut list,
        );
        let mut out = Vec::with_capacity(list.len() * HIT_SCORE_RECORD + 1);
        use bsr_game::GameplayType as G;
        for h in list.iter().filter(|h| h.at <= time) {
            let gameplay = match h.gameplay {
                G::BurstSliderHead => 1.0,
                G::BurstSliderElement => 2.0,
                G::Bomb => 3.0,
                _ => 0.0,
            };
            let d = h.definition.map(|v| v as f32);
            let q = h.world_rotation;
            let b = |v: bool| if v { 1.0 } else { 0.0 };
            let color = match h.color {
                bsr_format::beatmap::ColorType::A => 0.0,
                bsr_format::beatmap::ColorType::B => 1.0,
                bsr_format::beatmap::ColorType::None => -1.0,
            };
            out.extend_from_slice(&[
                h.kind.code(),
                gameplay,
                h.event as f32,
                h.spawn,
                h.anim_start,
                h.position.x,
                h.position.y,
                h.position.z,
                q.x,
                q.y,
                q.z,
                q.w,
                h.before as f32,
                h.center as f32,
                h.after_at(time) as f32,
                h.after_at(h.spawn) as f32,
                h.after_final as f32,
                b(h.finished_at(time)),
                b(h.finished_at(h.spawn)),
                d[0],
                d[1],
                d[2],
                d[3],
                d[4],
                d[5],
                h.cut_normal.x,
                h.cut_normal.y,
                h.cut_normal.z,
                h.note_position.x,
                h.note_position.y,
                h.note_position.z,
                h.cut_point.x,
                h.cut_point.y,
                h.cut_point.z,
                b(h.saber_type_ok),
                b(h.direction_ok),
                b(h.speed_ok),
                b(h.cut_too_soon),
                color,
                h.note_time,
                h.finish,
                b(h.late),
                h.ordinal as f32,
                h.at,
                h.master_at,
                h.master_position.x,
                h.master_position.y,
                h.master_position.z,
            ]);
        }
        out.push(level.replay.time_scale);
        out
    }

    /// FlyingScoreSpawner: CloseTo0 = AboveGround.
    pub fn floor_type(&self) -> i32 {
        self.renderer
            .env_tables()
            .and_then(|t| t.lighting["environmentSizeData"]["floorType"].as_i64())
            .map_or(-1, |v| v as i32)
    }

    pub fn set_hit_score_quads(&mut self, quads: &[f32]) {
        self.renderer.overlay.scores.clear();
        self.renderer.overlay.scores.extend(hud_quads(quads));
    }
}

/// A-Frame's msdf text shader at the atlas resolution, rounded as JS's Math.round (the page's
/// bytes).
pub fn msdf_alpha(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as f64, px[1] as f64, px[2] as f64);
        let median = r.min(g).max(r.max(g).min(b)) / 255.0;
        let a = ((0.5 - median) * 4.0 + 0.5).clamp(0.0, 1.0);
        px[..3].fill(255);
        px[3] = (a * 255.0 + 0.5).floor() as u8;
    }
}
