//! `ObjectRenderer::set_level_for_jump` keeps the saber trails across a jump change: the trails of a level built again
//! with another jump equal the kept ones, with and without smoothing, on whole and streamed replays. Passes vacuously
//! without the pcref catalog on disk.

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::saber_trail::SaberTrails;
use bsr_game::{FrameState, Game, JumpSetting, Level, Options, ViewOptions};

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

/// bigmirror vanilla, glassdesert vanilla (360), billie noodle and weave noodle (AssignPlayerToTrack).
const REPLAYS: [u64; 4] = [35110440, 34957323, 35118712, 35092222];

fn load(score_id: u64) -> Option<(LoadedMap, Replay)> {
    let bytes = std::fs::read(CATALOG).ok()?;
    let cat: Vec<serde_json::Value> = serde_json::from_slice(&bytes).expect("catalog.json");
    let e = cat.into_iter().find(|e| e["beatleaderScoreId"].as_u64() == Some(score_id))?;
    let s = |k: &str| e[k].as_str().expect(k).to_string();
    let data = std::fs::read(std::path::Path::new(MAPS).join(format!("{}.zip", s("hash")))).expect("map zip");
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files.load(&s("characteristic"), &s("difficulty")).expect("map").expect("complete");
    let replay = bsor::decode(&std::fs::read(s("replayFile")).expect("replay")).expect("bsor");
    Some((map, replay))
}

/// The two trails are the same rows every 50 ms of `a`'s saber poses.
fn same_trails(a: &mut Game, ta: &SaberTrails, tb: &SaberTrails) -> usize {
    let end = a.level().replay.times.last().copied().unwrap_or(0.0);
    let mut f = FrameState::default();
    let (mut ra, mut rb) = (Vec::new(), Vec::new());
    let mut n = 0;
    let mut t = 0.0f32;
    while t <= end {
        a.frame(t as f64, &mut f);
        for (hand, pose) in [(0, f.left_saber), (1, f.right_saber)] {
            let oa = ta.frame(hand, t, pose, f.player, glam::Vec4::ONE, &mut ra);
            let ob = tb.frame(hand, t, pose, f.player, glam::Vec4::ONE, &mut rb);
            assert_eq!(oa, ob, "t {t} hand {hand}");
            assert!(ra == rb, "trail rows differ at t {t} hand {hand}");
            n += 1;
        }
        t += 0.05;
    }
    n
}

#[test]
fn trails_survive_a_jump_change() {
    for id in REPLAYS {
        let Some((map, replay)) = load(id) else { return };
        for smoothing in [0.0, 0.1] {
            let view = ViewOptions { smoothing, ..ViewOptions::default() };
            let mut game = Game::new(Level::new(&map, &replay, &Options::default()));
            game.set_view(view);
            let kept = SaberTrails::new(game.level());
            // as bsr-web's set_jump_distance: with_jump, a new Game, the same view
            let mut jumped = Game::new(game.level().with_jump(&map, &replay, JumpSetting::Distance(17.0)));
            jumped.set_view(view);
            let t0 = std::time::Instant::now();
            let rebuilt = SaberTrails::new(jumped.level());
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let n = same_trails(&mut jumped, &kept, &rebuilt);
            println!("{id} smoothing {smoothing}: {n} trail frames equal (SaberTrails::new {ms:.1} ms, saved per jump change)");
        }
        // a streamed level: the jump change after 30 s of frames, then the rest of the frames arrive
        let cut = replay.frames.partition_point(|f| f.time < 30.0);
        let mut head = replay.clone();
        head.frames.truncate(cut);
        let game = Game::new(Level::streaming(&map, &head, &Options::default()));
        let mut kept = SaberTrails::new(game.level());
        let mut jumped = Game::new(game.level().with_jump(&map, &head, JumpSetting::Distance(17.0)));
        let mut rebuilt = SaberTrails::new(jumped.level());
        let rest = &replay.frames[cut..];
        jumped.append_frames(rest);
        jumped.finish_frames();
        kept.append_frames(jumped.level());
        rebuilt.append_frames(jumped.level());
        let n = same_trails(&mut jumped, &kept, &rebuilt);
        println!("{id} streamed: {n} trail frames equal");
    }
}
