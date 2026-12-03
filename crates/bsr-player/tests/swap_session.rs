//! The map view's switches (Player::swap_replay): a replay, or the map preview, swapped in on the map the player already
//! has must play exactly like a fresh load of it. Each case loads a map and a first replay in one player, draws a few of
//! its frames, swaps in a second replay (whole, then streamed, then the preview), and compares it with a second player
//! that loaded only that one: the session JSON, the status, the timeline, the hit sounds, the HUD's score, the jump, the
//! camera, the hit scores and held frames drawn natively, pixel for pixel. Skipped without an adapter, the packs
//! (web/envs, web/objects.bsobj.gz) or the replays: BSR_SWAP_DIR (default D:\bsq-perf\pcref\webparity: maps\<HASH>.zip,
//! replays\ or replays2\ <score id>.bsor).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn data_dir() -> PathBuf {
    std::env::var_os("BSR_SWAP_DIR").map_or_else(|| PathBuf::from(r"D:\bsq-perf\pcref\webparity"), PathBuf::from)
}

fn gz(p: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(p).ok()?;
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).ok()?;
    Some(raw)
}

fn replay_file(id: &str) -> Option<Vec<u8>> {
    let d = data_dir();
    std::fs::read(d.join("replays").join(format!("{id}.bsor"))).or_else(|_| std::fs::read(d.join("replays2").join(format!("{id}.bsor")))).ok()
}

/// The frame read back as tight RGBA rows.
fn read_back(gpu: &bsr_engine::Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("readback"), size: (row * h) as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } }, texture.size());
    gpu.queue.submit(Some(enc.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    (0..h).flat_map(|y| data[(y * row) as usize..(y * row + w * 4) as usize].to_vec()).collect()
}

const W: u32 = 320;
const H: u32 = 180;
const HELD_FRAMES: usize = 4;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;

struct Rig {
    p: bsr_player::Player,
    target: wgpu::Texture,
    errors: Arc<Mutex<Vec<String>>>,
    env: Option<String>,
}

/// Each rig's device destroyed when the rig goes: the file's tests make ~100 players in one process, and with the
/// devices left to their deferred release a later device creation crashed (D3D12).
impl Drop for Rig {
    fn drop(&mut self) {
        self.p.gpu().device.destroy();
    }
}

impl Rig {
    fn new(objects: &[u8]) -> Option<Rig> {
        let gpu = pollster::block_on(bsr_engine::Gpu::new(bsr_engine::gpu::instance(), None)).ok()?;
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = errors.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| sink.lock().unwrap().push(e.to_string())));
        let mut p = bsr_player::Player::new(gpu, FORMAT, bsr_player::Hooks::default());
        p.set_comparison(true);
        // no MSAA: its resolve is not part of what a swap could change
        if std::env::var_os("BSR_SWAP_MSAA").is_none() {
            p.set_anti_aliasing(0);
        }
        p.load_objects(objects).expect("objects");
        let target = p.gpu().device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test frame"),
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Some(Rig { p, target, errors, env: None })
    }

    /// The session's environment pack, once (the page keeps the loaded one across loads).
    fn env(&mut self, session: &serde_json::Value) {
        let name = session["environment"].as_str().unwrap_or_default().to_owned();
        if self.env.as_deref() == Some(name.as_str()) {
            return;
        }
        let scenes: serde_json::Value = serde_json::from_slice(&std::fs::read(root().join("web/envs/scenes.json")).expect("scenes.json")).unwrap();
        let file = scenes[&name].as_str().unwrap_or_else(|| panic!("no pack for {name}"));
        let pack = gz(&root().join(format!("web/envs/{file}.bsenv.gz"))).expect("pack");
        self.p.load_env(&pack).expect("load_env");
        self.env = Some(name);
    }

    fn setup(&mut self) -> serde_json::Value {
        loop {
            if let Some(out) = self.p.setup_step(f64::INFINITY).expect("setup_step") {
                return serde_json::from_str(&out).unwrap();
            }
        }
    }

    /// Everything the page reads of the session at `t`, and the held frame there (drawn HELD_FRAMES times: the first
    /// compiles, the later ones settle what a frame carries over to the next).
    fn at(&mut self, t: f64) -> (String, Vec<u8>) {
        let view = self.target.create_view(&Default::default());
        for _ in 0..HELD_FRAMES {
            assert!(self.p.prepare(t, W, H).expect("prepare"), "held at {t}");
            self.p.render(&view, W, H, t);
            self.p.finish_frame();
        }
        let px = read_back(self.p.gpu(), &self.target, W, H);
        let mut status: serde_json::Value = serde_json::from_str(&self.p.status()).unwrap();
        status.as_object_mut().unwrap().remove("started");
        let numbers = serde_json::json!({
            "status": status,
            "replay": serde_json::from_str::<serde_json::Value>(&self.p.replay_status()).unwrap(),
            "hud": self.p.score_hud(),
            "jump": self.p.jump_info(t as f32),
            "camera": self.p.camera_pose(),
            "hitScores": self.p.hit_scores(t as f32, 1.0),
            "fps": self.p.replay_fps(t as f32),
            "frameTime": self.p.frame_time(t),
        });
        (numbers.to_string(), px)
    }

    /// The session's whole-replay readings (none depends on the time).
    fn whole(&self) -> String {
        serde_json::json!({
            "timeline": self.p.timeline(),
            "cutSounds": self.p.cut_sounds(),
            "envelopes": self.p.cut_sound_envelopes(),
            "real": self.p.hit_times(true),
            "times": self.p.hit_times(false),
            "bookmarks": self.p.map_bookmarks(),
            "bpm": self.p.bpm_regions(),
        })
        .to_string()
    }
}

/// How a replay arrives: whole (download-files-first, local files) or streamed (the head, the tail with the last frame,
/// the first `n` frames before the start, the rest after the setup).
#[derive(Clone, Copy, Debug)]
enum Feed {
    Whole,
    Streamed(usize),
}

fn feed_replay(p: &mut bsr_player::Player, bsor: &[u8], feed: Feed) -> Option<Vec<u8>> {
    match feed {
        Feed::Whole => {
            p.replay_whole(bsor).expect("replay_whole");
            None
        }
        Feed::Streamed(n) => {
            let info: serde_json::Value = serde_json::from_str(&p.replay_head(bsor).expect("replay_head").expect("head")).unwrap();
            let (at, end) = (info["framesAt"].as_u64().unwrap() as usize, info["framesEnd"].as_u64().unwrap() as usize);
            p.replay_last_frame(&bsor[end - 92..end]);
            p.replay_tail(&bsor[end..]).expect("replay_tail");
            let first = (at + 4 + n * 92).min(end);
            p.replay_frames(&bsor[at + 4..first]);
            Some(bsor[first..end].to_vec())
        }
    }
}

/// The rest of a streamed replay's frames, in chunks as a response brings them, then its end.
fn finish_frames(p: &mut bsr_player::Player, rest: Option<Vec<u8>>) {
    let Some(rest) = rest else { return };
    for chunk in rest.chunks(64 * 1024 + 36) {
        p.replay_frames(chunk);
    }
    p.replay_frames_done();
}

struct Case {
    name: &'static str,
    hash: &'static str,
    mode: &'static str,
    difficulty: &'static str,
    /// the first replay, then the ones swapped in after it
    replays: &'static [&'static str],
    times: &'static [f64],
}

const CASES: &[Case] = &[
    // vanilla bigmirror: a plain replay, a Super Fast one (time scale 1.5), a Pro Mode one
    Case { name: "f91e", hash: "559113D5C4247438C6ECAD852C61D03D79396AF1", mode: "Standard", difficulty: "ExpertPlus", replays: &["35110440", "5237046", "4863480"], times: &[15.0, 61.5, 120.25] },
    // Noodle (bts): Heck's tracks, the player track
    Case { name: "23f6b", hash: "E45B69A9428505E93F73F1BDC43909D43FC844E3", mode: "Standard", difficulty: "ExpertPlus", replays: &["35118288", "1798285"], times: &[30.0, 95.5, 200.0] },
    // 360 (glassdesert): the lane rotation, the HUD's yaw
    Case { name: "849a", hash: "580EB7D1614A35D192722F748400C9896AC9527D", mode: "360Degree", difficulty: "ExpertPlus", replays: &["34957323", "15357751"], times: &[20.0, 80.0, 150.5] },
    // Chroma (bigmirror)
    Case { name: "12ad1", hash: "03FCB98091E50600D9D777251D765C53384C2735", mode: "Standard", difficulty: "ExpertPlus", replays: &["35100840", "714835"], times: &[25.0, 90.0, 160.0] },
];

/// A fresh player's session of `bsor` (None: the map preview) on the map zip.
fn fresh(objects: &[u8], zip: &[u8], case: &Case, bsor: Option<&[u8]>, feed: Feed) -> Option<(Rig, serde_json::Value)> {
    let mut b = Rig::new(objects)?;
    b.p.reset("", "");
    let rest = match bsor {
        Some(bytes) => feed_replay(&mut b.p, bytes, feed),
        None => None,
    };
    b.p.map_zip_push(zip).expect("zip");
    b.p.map_zip_end().expect("zip end");
    let started = match bsor {
        Some(_) => b.p.start().expect("start"),
        None => {
            b.p.set_played(case.mode, case.difficulty);
            b.p.start_preview(false).expect("start_preview")
        }
    };
    assert!(started, "{}: the fresh session did not start", case.name);
    let session = b.setup();
    b.env(&session);
    finish_frames(&mut b.p, rest);
    Some((b, session))
}

/// The channel values two frames differ in, and the largest difference.
fn pixel_diff(pa: &[u8], pb: &[u8]) -> (usize, u8) {
    let (mut n, mut max) = (0usize, 0u8);
    for (x, y) in pa.iter().zip(pb) {
        if x != y {
            n += 1;
            max = max.max(x.abs_diff(*y));
        }
    }
    (n, max)
}

/// Swapped `a` vs fresh `b`, and fresh `b` vs a second fresh `c` (the run-to-run noise of two players drawing the
/// same session). The numbers must be equal; the frames as equal as two fresh players' (`noise`: the largest
/// difference allowed beyond theirs, in levels).
fn compare(case: &Case, what: &str, a: &mut Rig, sa: &serde_json::Value, b: &mut Rig, sb: &serde_json::Value, c: &mut Rig) -> Vec<String> {
    let mut bad = Vec::new();
    if sa != sb {
        bad.push(format!("{what}: session JSON differs:\n  swapped {sa}\n  fresh   {sb}"));
    }
    if a.whole() != b.whole() {
        bad.push(format!("{what}: timeline / hit sounds / bookmarks differ"));
    }
    let mut lines = Vec::new();
    for &t in case.times {
        let (na, pa) = a.at(t);
        let (nb, pb) = b.at(t);
        let (_, pc) = c.at(t);
        if na != nb {
            bad.push(format!("{what} at {t}: numbers differ:\n  swapped {na}\n  fresh   {nb}"));
        }
        let (n, max) = pixel_diff(&pa, &pb);
        let (n0, max0) = pixel_diff(&pb, &pc);
        lines.push(format!("{t}: swapped/fresh {n} values (max {max}), fresh/fresh {n0} (max {max0})"));
        if max > max0.max(NOISE_LEVELS) {
            bad.push(format!("{what} at {t}: {n} channel values differ (max {max}); two fresh players {n0} (max {max0})"));
        }
    }
    eprintln!("{} {what}: {}; {}", case.name, if bad.is_empty() { "equal" } else { "DIFFER" }, lines.join("; "));
    bad
}

/// The largest frame difference a swap may show beyond two fresh players' own (levels of 255).
const NOISE_LEVELS: u8 = 0;

/// A streamed replay's light show past the frames it was set up on: the player moves the show onto the frames received
/// before the song time reaches the end of its own. The frames drawn past the setup's last frame, with the rest of the
/// frames in but not their end, equal a whole replay's.
#[test]
fn streamed_light_show_follows_the_frames() {
    let Some(objects) = gz(&root().join("web/objects.bsobj.gz")) else {
        eprintln!("no objects file: skipped");
        return;
    };
    let case = &CASES[0];
    let (Ok(zip), Some(bsor)) = (std::fs::read(data_dir().join("maps").join(format!("{}.zip", case.hash))), replay_file(case.replays[0])) else {
        eprintln!("map or replay missing: skipped");
        return;
    };
    let Some(mut a) = Rig::new(&objects) else {
        eprintln!("no adapter: skipped");
        return;
    };
    a.p.reset(case.mode, case.difficulty);
    // 20 s of frames at the start (the page's start at 15 s: READY_AHEAD past it)
    let rest = feed_replay(&mut a.p, &bsor, Feed::Streamed(90 * 20)).unwrap();
    a.p.map_zip_push(&zip).expect("zip");
    a.p.map_zip_end().expect("zip end");
    assert!(a.p.start().expect("start"));
    let sa = a.setup();
    a.env(&sa);
    a.at(15.0);
    // the rest of the frames arrive while it plays; their end not yet
    for chunk in rest.chunks(64 * 1024) {
        a.p.replay_frames(chunk);
    }
    let Some((mut b, _)) = fresh(&objects, &zip, case, Some(&bsor), Feed::Whole) else { return };
    let Some((mut c, _)) = fresh(&objects, &zip, case, Some(&bsor), Feed::Whole) else { return };
    let mut bad = Vec::new();
    let mut lines = Vec::new();
    for t in [19.0, 24.0, 40.0, 61.5] {
        let (na, pa) = a.at(t);
        let (nb, pb) = b.at(t);
        let (_, pc) = c.at(t);
        let hud = |n: &str| serde_json::from_str::<serde_json::Value>(n).unwrap()["hud"].clone();
        if hud(&na) != hud(&nb) {
            bad.push(format!("at {t}: the HUD differs"));
        }
        let (n, max) = pixel_diff(&pa, &pb);
        let (n0, max0) = pixel_diff(&pb, &pc);
        lines.push(format!("{t}: streamed/whole {n} values (max {max}), whole/whole {n0} (max {max0})"));
        if max > max0.max(NOISE_LEVELS) {
            bad.push(format!("at {t}: {n} channel values differ (max {max}); two whole loads {n0} (max {max0})"));
        }
    }
    eprintln!("streamed light show past its setup's frames: {}; {}", if bad.is_empty() { "equal to the whole replay's" } else { "DIFFERS" }, lines.join("; "));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn swapped_sessions_equal_fresh_loads() {
    let Some(objects) = gz(&root().join("web/objects.bsobj.gz")) else {
        eprintln!("no objects file: skipped");
        return;
    };
    let mut bad = Vec::new();
    let mut ran = 0;
    for case in CASES {
        let zip = std::fs::read(data_dir().join("maps").join(format!("{}.zip", case.hash)));
        let replays: Option<Vec<Vec<u8>>> = case.replays.iter().map(|id| replay_file(id)).collect();
        let (Ok(zip), Some(replays)) = (zip, replays) else {
            eprintln!("{}: map or replays missing: skipped", case.name);
            continue;
        };
        // the map view's player: the first replay streamed as the page loads it, its frames drawn
        let Some(mut a) = Rig::new(&objects) else {
            eprintln!("no adapter: skipped");
            return;
        };
        a.p.reset(case.mode, case.difficulty);
        let rest = feed_replay(&mut a.p, &replays[0], Feed::Streamed(1500));
        a.p.map_zip_push(&zip).expect("zip");
        a.p.map_zip_end().expect("zip end");
        assert!(a.p.start().expect("start"));
        let first = a.setup();
        a.env(&first);
        finish_frames(&mut a.p, rest);
        for &t in case.times {
            a.at(t);
        }
        // another difficulty is not a swap
        assert!(!a.p.swap_replay(case.mode, "Easy") || case.difficulty == "Easy", "{}: swap to another difficulty", case.name);
        let mut chain: Vec<(Option<usize>, Feed)> = case.replays.iter().enumerate().skip(1).map(|(k, _)| (Some(k), if k % 2 == 1 { Feed::Whole } else { Feed::Streamed(900) })).collect();
        // then the preview, and the second replay streamed after it
        chain.push((None, Feed::Whole));
        chain.push((Some(1), Feed::Streamed(2000)));
        for (k, feed) in chain {
            assert!(a.p.swap_replay(case.mode, case.difficulty), "{}: swap refused", case.name);
            let bsor = k.map(|k| &replays[k][..]);
            let rest = bsor.and_then(|b| feed_replay(&mut a.p, b, feed));
            let started = match bsor {
                Some(_) => a.p.start().expect("start"),
                None => a.p.start_preview(false).expect("start_preview"),
            };
            assert!(started, "{}: the swapped session did not start", case.name);
            let sa = a.setup();
            a.env(&sa);
            finish_frames(&mut a.p, rest);
            let Some((mut b, sb)) = fresh(&objects, &zip, case, bsor, feed) else { return };
            let Some((mut c, _)) = fresh(&objects, &zip, case, bsor, feed) else { return };
            let what = match k {
                Some(k) => format!("replay {} ({feed:?})", case.replays[k]),
                None => "preview".to_owned(),
            };
            bad.extend(compare(case, &what, &mut a, &sa, &mut b, &sb, &mut c));
            let errors = b.errors.lock().unwrap();
            assert!(errors.is_empty(), "fresh player: {} validation errors, the first: {}", errors.len(), errors[0]);
        }
        let errors = a.errors.lock().unwrap();
        assert!(errors.is_empty(), "swapped player: {} validation errors, the first: {}", errors.len(), errors[0]);
        ran += 1;
    }
    assert!(bad.is_empty(), "{} differences:\n{}", bad.len(), bad.join("\n"));
    eprintln!("{ran} cases: every swapped session equals its fresh load");
}

/// The same chain staged beside the session that plays (Player::stage_replay, stage_focus, stage_commit): while a switch
/// is staged the playing session draws exactly as a player that never staged anything, a cancelled staging leaves it
/// so too, and each committed session equals a fresh load of its replay or the preview.
#[test]
fn staged_sessions_equal_fresh_loads() {
    let Some(objects) = gz(&root().join("web/objects.bsobj.gz")) else {
        eprintln!("no objects file: skipped");
        return;
    };
    let mut bad = Vec::new();
    let mut ran = 0;
    for case in CASES {
        let zip = std::fs::read(data_dir().join("maps").join(format!("{}.zip", case.hash)));
        let replays: Option<Vec<Vec<u8>>> = case.replays.iter().map(|id| replay_file(id)).collect();
        let (Ok(zip), Some(replays)) = (zip, replays) else {
            eprintln!("{}: map or replays missing: skipped", case.name);
            continue;
        };
        let Some(mut a) = Rig::new(&objects) else {
            eprintln!("no adapter: skipped");
            return;
        };
        a.p.reset(case.mode, case.difficulty);
        let first_feed = Feed::Streamed(1500);
        let rest = feed_replay(&mut a.p, &replays[0], first_feed);
        a.p.map_zip_push(&zip).expect("zip");
        a.p.map_zip_end().expect("zip end");
        assert!(a.p.start().expect("start"));
        let first = a.setup();
        a.env(&first);
        finish_frames(&mut a.p, rest);
        for &t in case.times {
            a.at(t);
        }
        // nothing to stage on another difficulty, and nothing to commit before a staged setup is done
        assert!(!a.p.stage_replay(case.mode, "Easy") || case.difficulty == "Easy", "{}: staged another difficulty", case.name);
        assert!(a.p.stage_commit().expect("commit").is_none(), "{}: a commit without a staged switch", case.name);
        // the player that never stages: the replay that plays, loaded fresh the same way
        let Some((mut playing, _)) = fresh(&objects, &zip, case, Some(&replays[0]), first_feed) else { return };
        let tp = case.times[1];
        let check_playing = |a: &mut Rig, playing: &mut Rig, what: &str, bad: &mut Vec<String>| {
            let (na, pa) = a.at(tp);
            let (nb, pb) = playing.at(tp);
            if na != nb {
                bad.push(format!("{} {what}: the playing session's numbers changed:\n  staged  {na}\n  alone   {nb}", case.name));
            }
            let (n, max) = pixel_diff(&pa, &pb);
            if max > NOISE_LEVELS {
                bad.push(format!("{} {what}: the playing session's frame changed: {n} values (max {max})", case.name));
            }
        };
        // a staged switch cancelled half way (its frames in, its setup begun)
        assert!(a.p.stage_replay(case.mode, case.difficulty), "{}: stage refused", case.name);
        assert!(a.p.stage_focus(true));
        let _ = feed_replay(&mut a.p, &replays[1], Feed::Streamed(900));
        assert!(a.p.start().expect("staged start"));
        let _ = a.p.setup_step(0.0).expect("staged step");
        assert!(a.p.stage_focus(false));
        check_playing(&mut a, &mut playing, "while a staged switch is cancelled", &mut bad);
        a.p.stage_cancel();
        assert!(!a.p.stage_ready() && !a.p.stage_focus(true), "{}: the cancelled switch is still staged", case.name);
        check_playing(&mut a, &mut playing, "after a cancelled switch", &mut bad);
        let mut chain: Vec<(Option<usize>, Feed)> = case.replays.iter().enumerate().skip(1).map(|(k, _)| (Some(k), if k % 2 == 1 { Feed::Whole } else { Feed::Streamed(900) })).collect();
        chain.push((None, Feed::Whole));
        chain.push((Some(1), Feed::Streamed(2000)));
        for (k, feed) in chain {
            assert!(a.p.stage_replay(case.mode, case.difficulty), "{}: stage refused", case.name);
            let bsor = k.map(|k| &replays[k][..]);
            // the page's loader: every call focused; the playing session draws between them
            assert!(a.p.stage_focus(true));
            let rest = bsor.and_then(|b| feed_replay(&mut a.p, b, feed));
            let started = match bsor {
                Some(_) => a.p.start().expect("start"),
                None => a.p.start_preview(false).expect("start_preview"),
            };
            assert!(started, "{}: the staged session did not start", case.name);
            assert!(a.p.stage_focus(false));
            let what = match k {
                Some(k) => format!("staged replay {} ({feed:?})", case.replays[k]),
                None => "staged preview".to_owned(),
            };
            let mut steps = 0;
            loop {
                assert!(a.p.stage_focus(true));
                let out = a.p.setup_step(2.0).expect("staged setup_step");
                assert!(a.p.stage_focus(false));
                if out.is_some() {
                    break;
                }
                steps += 1;
                if steps % 8 == 1 {
                    check_playing(&mut a, &mut playing, &format!("while {what} is set up"), &mut bad);
                }
            }
            assert!(a.p.stage_ready(), "{}: {what}: the setup returned but is not ready", case.name);
            check_playing(&mut a, &mut playing, &format!("with {what} ready"), &mut bad);
            // its later frames arrive before the switch (the page commits once they pass the song time)
            assert!(a.p.stage_focus(true));
            finish_frames(&mut a.p, rest);
            assert!(a.p.stage_focus(false));
            let sa: serde_json::Value = serde_json::from_str(&a.p.stage_commit().expect("stage_commit").expect("ready to commit")).unwrap();
            assert!(!a.p.stage_ready() && !a.p.stage_focus(true), "{}: {what}: still staged after its commit", case.name);
            a.env(&sa);
            let Some((mut b, sb)) = fresh(&objects, &zip, case, bsor, feed) else { return };
            let Some((mut c, _)) = fresh(&objects, &zip, case, bsor, feed) else { return };
            bad.extend(compare(case, &what, &mut a, &sa, &mut b, &sb, &mut c));
            let errors = b.errors.lock().unwrap();
            assert!(errors.is_empty(), "fresh player: {} validation errors, the first: {}", errors.len(), errors[0]);
            drop(errors);
            // the next switch is staged beside this one: the player that never stages plays this replay
            playing = b;
        }
        let errors = a.errors.lock().unwrap();
        assert!(errors.is_empty(), "staging player: {} validation errors, the first: {}", errors.len(), errors[0]);
        ran += 1;
    }
    assert!(bad.is_empty(), "{} differences:\n{}", bad.len(), bad.join("\n"));
    eprintln!("{ran} cases: every staged session equals its fresh load, the playing ones undisturbed");
}
