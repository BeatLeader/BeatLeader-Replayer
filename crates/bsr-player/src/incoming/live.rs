use crate::hooks::Clock;
use crate::incoming::replay::info_json;
use crate::session::set_game;
use crate::to_err;
use crate::{Error, Player};
use bsr_format::bsor;
use bsr_format::bsor::{ReplayInfo, ReplaySections};

pub(crate) fn live_info_struct(bytes: &[u8]) -> Result<ReplayInfo, Error> {
    let mut head = Vec::with_capacity(bytes.len() + 11);
    head.extend_from_slice(&bsor::MAGIC.to_le_bytes());
    head.push(1);
    head.push(0);
    head.extend_from_slice(bytes);
    head.push(1);
    head.extend_from_slice(&0i32.to_le_bytes());
    match bsor::decode_head(&head).map_err(to_err)? {
        Some((info, layout)) if layout.frames_at == head.len() - 4 => Ok(info),
        _ => Err(Error::new("a live info section that is not one ReplayInfo")),
    }
}

impl Player {
    pub fn live_info(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let info = live_info_struct(bytes)?;
        let out = info_json(&info, None).to_string();
        let incoming = &mut self.incoming;
        if incoming.mode.is_empty() {
            incoming.mode = info.mode.clone();
            incoming.difficulty = info.difficulty.clone();
        }
        incoming.info = Some(info);
        incoming.layout = None;
        incoming
            .sections
            .get_or_insert_with(ReplaySections::default);
        incoming.live = true;
        Ok(out)
    }

    /// A pause comes twice (duration 0 at its start, the real duration at the resume): the second
    /// replaces the first.
    pub fn live_events(&mut self, bytes: &[u8]) -> Result<u32, Error> {
        let kind = *bytes
            .first()
            .ok_or_else(|| Error::new("an empty live section"))?;
        if !(2..=5).contains(&kind) {
            return Err(Error::new(&format!(
                "not a live event section: type {kind}"
            )));
        }
        let tail = bsor::decode_tail(bytes).map_err(to_err)?;
        let incoming = &mut self.incoming;
        let sections = incoming
            .sections
            .get_or_insert_with(ReplaySections::default);
        let mut earliest = f32::INFINITY;
        let count = tail.notes.len() + tail.walls.len() + tail.heights.len() + tail.pauses.len();
        for n in tail.notes {
            earliest = earliest.min(n.event_time);
            sections.notes.push(n);
        }
        for w in tail.walls {
            earliest = earliest.min(w.time);
            sections.walls.push(w);
        }
        for h in tail.heights {
            earliest = earliest.min(h.time);
            sections.heights.push(h);
        }
        for p in tail.pauses {
            earliest = earliest.min(p.time);
            match sections.pauses.last_mut() {
                Some(last) if last.duration == 0 && last.time.to_bits() == p.time.to_bits() => {
                    *last = p
                }
                _ => sections.pauses.push(p),
            }
        }
        if count > 0 {
            incoming.live_rev += 1;
            incoming.live_earliest =
                Some(incoming.live_earliest.map_or(earliest, |e| e.min(earliest)));
        }
        Ok(count as u32)
    }

    pub fn live_end_info(
        &mut self,
        bytes: &[u8],
        end_type: i32,
        fail_time: f32,
    ) -> Result<(), Error> {
        let mut info = live_info_struct(bytes)?;
        if fail_time > 0.0 {
            info.fail_time = fail_time;
        }
        let incoming = &mut self.incoming;
        incoming.info = Some(info);
        incoming.live_end_type = Some(end_type);
        incoming.live_rev += 1;
        incoming.live_earliest = Some(f32::NEG_INFINITY);
        Ok(())
    }

    pub fn live_apply(&mut self, time: f64, lead: f32) -> bool {
        let incoming = &self.incoming;
        if !incoming.live || incoming.live_rev == incoming.live_applied || self.session.is_none() {
            return false;
        }
        if !incoming
            .live_earliest
            .is_some_and(|e| lead.is_infinite() || time as f32 + lead >= e)
        {
            return false;
        }
        self.flush_frames();
        let clock = Clock::new();
        let Some(session) = &mut self.session else {
            return false;
        };
        let incoming = &mut self.incoming;
        let Some(sections) = &incoming.sections else {
            return false;
        };
        session.replay.notes.clone_from(&sections.notes);
        session.replay.walls.clone_from(&sections.walls);
        session.replay.heights.clone_from(&sections.heights);
        session.replay.pauses.clone_from(&sections.pauses);
        if let Some(info) = &incoming.info {
            session.replay.info.clone_from(info);
        }
        session.replay.dropped_frames = incoming.reader.dropped;
        session.replay.custom_data.clone_from(&incoming.custom_data);
        let mut split = [0.0; 5];
        let lap = Clock::new();
        let level = session
            .game
            .level()
            .with_jump(&session.map, &session.replay, self.jump);
        split[0] = lap.lap();
        session.scoring = bsr_game::scoring::Scoring::new(&level, &session.replay);
        split[1] = lap.lap();
        set_game(session, level, &self.view);
        if let Some(hit_scores) = &mut session.hit_scores {
            hit_scores.level_replaced(session.game.level(), &session.replay);
        }
        split[2] = lap.lap();
        self.renderer
            .objects
            .set_level_for_jump(session.game.level());
        self.renderer
            .objects
            .set_cut_infos(session.game.level(), &session.replay.notes);
        split[3] = lap.lap();
        if let Some((show, _)) = &mut session.lights {
            show.set_level(session.game.level());
        }
        split[4] = lap.lap();
        incoming.live_applied = incoming.live_rev;
        incoming.live_earliest = None;
        incoming.live_last_split = split;
        let ms = clock.lap();
        incoming.live_applies += 1;
        incoming.live_last_ms = ms;
        incoming.live_max_ms = incoming.live_max_ms.max(ms);
        true
    }
}
