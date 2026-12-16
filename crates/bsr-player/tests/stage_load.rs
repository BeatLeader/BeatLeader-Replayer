//! Skipped without the data: BSR_STAGE_DIR (maps\<HASH>.zip, replays\<score id>.bsor).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("BSR_STAGE_DIR").map(PathBuf::from)
}

fn gz(p: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(p).ok()?;
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut raw).ok()?;
    Some(raw)
}

fn read_back(gpu: &bsr_engine::Gpu, texture: &wgpu::Texture, w: u32, h: u32) -> Vec<u8> {
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    gpu.queue.submit(Some(enc.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = slice.get_mapped_range().expect("mapped");
    (0..h)
        .flat_map(|y| data[(y * row) as usize..(y * row + w * 4) as usize].to_vec())
        .collect()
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

impl Rig {
    /// The device destroyed at once, not left to its deferred release: with many players in one process a later
    /// device creation crashed (D3D12).
    fn close(self) {
        self.p.gpu().device.destroy();
    }

    fn new(objects: &[u8]) -> Option<Rig> {
        let gpu =
            pollster::block_on(bsr_engine::Gpu::new(bsr_engine::gpu::instance(), None)).ok()?;
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = errors.clone();
        gpu.device
            .on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
                sink.lock().unwrap().push(e.to_string())
            }));
        let mut p = bsr_player::Player::new(gpu, FORMAT, bsr_player::Hooks::default());
        p.set_comparison(true);
        p.set_anti_aliasing(0);
        p.load_objects(objects).expect("objects");
        let target = p.gpu().device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test frame"),
            size: wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        Some(Rig {
            p,
            target,
            errors,
            env: None,
        })
    }

    fn env(&mut self, session: &serde_json::Value) {
        let name = session["environment"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if self.env.as_deref() == Some(name.as_str()) {
            return;
        }
        let scenes: serde_json::Value = serde_json::from_slice(
            &std::fs::read(root().join("web/envs/scenes.json")).expect("scenes.json"),
        )
        .unwrap();
        let file = scenes[&name]
            .as_str()
            .unwrap_or_else(|| panic!("no pack for {name}"));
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
            "vivify": self.p.vivify_request(),
        });
        (numbers.to_string(), px)
    }

    fn whole(&self) -> String {
        serde_json::json!({
            "timeline": self.p.timeline(),
            "cutSounds": self.p.cut_sounds(),
            "envelopes": self.p.cut_sound_envelopes(),
            "real": self.p.hit_times(true),
            "times": self.p.hit_times(false),
            "bookmarks": self.p.map_bookmarks(),
            "bpm": self.p.bpm_regions(),
            "cover": self.p.map_cover_name(),
            "difficulties": self.p.map_difficulties(),
        })
        .to_string()
    }
}

fn feed_replay(
    p: &mut bsr_player::Player,
    bsor: &[u8],
    streamed: Option<usize>,
) -> Option<Vec<u8>> {
    match streamed {
        None => {
            p.replay_whole(bsor).expect("replay_whole");
            None
        }
        Some(n) => {
            let info: serde_json::Value =
                serde_json::from_str(&p.replay_head(bsor).expect("replay_head").expect("head"))
                    .unwrap();
            let (at, end) = (
                info["framesAt"].as_u64().unwrap() as usize,
                info["framesEnd"].as_u64().unwrap() as usize,
            );
            p.replay_last_frame(&bsor[end - 92..end]);
            p.replay_tail(&bsor[end..]).expect("replay_tail");
            let first = (at + 4 + n * 92).min(end);
            p.replay_frames(&bsor[at + 4..first]);
            Some(bsor[first..end].to_vec())
        }
    }
}

fn finish_frames(p: &mut bsr_player::Player, rest: Option<Vec<u8>>) {
    let Some(rest) = rest else { return };
    for chunk in rest.chunks(64 * 1024 + 36) {
        p.replay_frames(chunk);
    }
    p.replay_frames_done();
}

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

struct Load {
    score: &'static str,
    hash: &'static str,
    mode: &'static str,
    difficulty: &'static str,
    streamed: Option<usize>,
    times: &'static [f64],
}

const PLAYING: Load = Load {
    score: "35110440",
    hash: "559113D5C4247438C6ECAD852C61D03D79396AF1",
    mode: "Standard",
    difficulty: "ExpertPlus",
    streamed: Some(1500),
    times: &[15.0, 61.5],
};
const CHAIN: &[Load] = &[
    Load {
        score: "35100840",
        hash: "03FCB98091E50600D9D777251D765C53384C2735",
        mode: "Standard",
        difficulty: "ExpertPlus",
        streamed: Some(900),
        times: &[25.0, 90.0, 160.0],
    },
    Load {
        score: "5237046",
        hash: "559113D5C4247438C6ECAD852C61D03D79396AF1",
        mode: "Standard",
        difficulty: "ExpertPlus",
        streamed: None,
        times: &[20.5, 80.25],
    },
    Load {
        score: "35100840",
        hash: "03FCB98091E50600D9D777251D765C53384C2735",
        mode: "Standard",
        difficulty: "ExpertPlus",
        streamed: None,
        times: &[40.0, 120.0],
    },
];

fn files(dir: &Path, l: &Load) -> Option<(Vec<u8>, Vec<u8>)> {
    Some((
        std::fs::read(dir.join("maps").join(format!("{}.zip", l.hash))).ok()?,
        std::fs::read(dir.join("replays").join(format!("{}.bsor", l.score))).ok()?,
    ))
}

fn fresh(objects: &[u8], zip: &[u8], bsor: &[u8], l: &Load) -> Option<(Rig, serde_json::Value)> {
    let mut b = Rig::new(objects)?;
    b.p.reset(l.mode, l.difficulty);
    let rest = feed_replay(&mut b.p, bsor, l.streamed);
    b.p.map_zip_push(zip).expect("zip");
    b.p.map_zip_end().expect("zip end");
    assert!(
        b.p.start().expect("start"),
        "{}: the fresh session did not start",
        l.score
    );
    let session = b.setup();
    b.env(&session);
    finish_frames(&mut b.p, rest);
    Some((b, session))
}

#[test]
fn staged_loads_of_other_maps_equal_fresh_loads() {
    let Some(dir) = data_dir() else {
        eprintln!("BSR_STAGE_DIR not set: skipped");
        return;
    };
    let Some(objects) = gz(&root().join("web/objects.bsobj.gz")) else {
        eprintln!("no objects file: skipped");
        return;
    };
    let Some((zip0, bsor0)) = files(&dir, &PLAYING) else {
        eprintln!("data missing: skipped");
        return;
    };
    let Some(mut a) = Rig::new(&objects) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let mut bad: Vec<String> = Vec::new();
    a.p.reset(PLAYING.mode, PLAYING.difficulty);
    let rest = feed_replay(&mut a.p, &bsor0, PLAYING.streamed);
    a.p.map_zip_push(&zip0).expect("zip");
    a.p.map_zip_end().expect("zip end");
    assert!(a.p.start().expect("start"));
    let first = a.setup();
    a.env(&first);
    finish_frames(&mut a.p, rest);
    for &t in PLAYING.times {
        a.at(t);
    }
    assert!(a.p.stage_commit().expect("commit").is_none());
    let Some((mut playing, _)) = fresh(&objects, &zip0, &bsor0, &PLAYING) else {
        a.close();
        return;
    };
    let mut tp = PLAYING.times[1];
    let check_playing =
        |a: &mut Rig, playing: &mut Rig, tp: f64, what: &str, bad: &mut Vec<String>| {
            let (na, pa) = a.at(tp);
            let (nb, pb) = playing.at(tp);
            if na != nb {
                bad.push(format!(
                "{what}: the playing session's numbers changed:\n  staged  {na}\n  alone   {nb}"
            ));
            }
            let (n, max) = pixel_diff(&pa, &pb);
            if max > 0 {
                bad.push(format!(
                    "{what}: the playing session's frame changed: {n} values (max {max})"
                ));
            }
        };
    {
        let (zip, bsor) = files(&dir, &CHAIN[0]).expect("data");
        assert!(
            a.p.stage_load(CHAIN[0].mode, CHAIN[0].difficulty),
            "stage_load refused"
        );
        assert!(a.p.stage_focus(true));
        let _ = feed_replay(&mut a.p, &bsor, Some(900));
        a.p.map_zip_push(&zip).expect("staged zip");
        a.p.map_zip_end().expect("staged zip end");
        assert!(a.p.start().expect("staged start"));
        let _ = a.p.setup_step(0.0).expect("staged step");
        assert!(a.p.stage_focus(false));
        check_playing(
            &mut a,
            &mut playing,
            tp,
            "while a staged load is cancelled",
            &mut bad,
        );
        a.p.stage_cancel();
        assert!(
            !a.p.stage_ready() && !a.p.stage_focus(true),
            "the cancelled load is still staged"
        );
        check_playing(&mut a, &mut playing, tp, "after a cancelled load", &mut bad);
        assert!(
            a.p.map_difficulties() != "null",
            "the playing map's files went with the cancelled load"
        );
    }
    for l in CHAIN {
        let (zip, bsor) = files(&dir, l).expect("data");
        let what = format!(
            "staged load of {} {} ({:?})",
            l.score,
            &l.hash[..5],
            l.streamed
        );
        assert!(a.p.stage_load(l.mode, l.difficulty), "{what}: refused");
        assert!(a.p.stage_focus(true));
        let rest = feed_replay(&mut a.p, &bsor, l.streamed);
        assert!(a.p.stage_focus(false));
        check_playing(
            &mut a,
            &mut playing,
            tp,
            &format!("{what}: its replay in"),
            &mut bad,
        );
        for chunk in zip.chunks(256 * 1024) {
            assert!(a.p.stage_focus(true));
            a.p.map_zip_push(chunk).expect("staged zip chunk");
            assert!(a.p.stage_focus(false));
        }
        assert!(a.p.stage_focus(true));
        a.p.map_zip_end().expect("staged zip end");
        assert!(a.p.start().expect("staged start"), "{what}: did not start");
        assert!(a.p.stage_focus(false));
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
                check_playing(
                    &mut a,
                    &mut playing,
                    tp,
                    &format!("while {what} is set up"),
                    &mut bad,
                );
            }
        }
        assert!(
            a.p.stage_ready(),
            "{what}: the setup returned but is not ready"
        );
        check_playing(
            &mut a,
            &mut playing,
            tp,
            &format!("with {what} ready"),
            &mut bad,
        );
        assert!(a.p.stage_focus(true));
        finish_frames(&mut a.p, rest);
        assert!(a.p.stage_focus(false));
        let sa: serde_json::Value = serde_json::from_str(
            &a.p.stage_commit()
                .expect("stage_commit")
                .expect("ready to commit"),
        )
        .unwrap();
        assert!(
            !a.p.stage_ready() && !a.p.stage_focus(true),
            "{what}: still staged after its commit"
        );
        a.env(&sa);
        let Some((mut b, sb)) = fresh(&objects, &zip, &bsor, l) else {
            a.close();
            playing.close();
            return;
        };
        let Some((mut c, _)) = fresh(&objects, &zip, &bsor, l) else {
            a.close();
            playing.close();
            b.close();
            return;
        };
        if sa != sb {
            bad.push(format!(
                "{what}: session JSON differs:\n  staged {sa}\n  fresh  {sb}"
            ));
        }
        if a.whole() != b.whole() {
            bad.push(format!(
                "{what}: timeline / hit sounds / bookmarks / map differ"
            ));
        }
        let mut lines = Vec::new();
        for &t in l.times {
            let (na, pa) = a.at(t);
            let (nb, pb) = b.at(t);
            let (_, pc) = c.at(t);
            if na != nb {
                bad.push(format!(
                    "{what} at {t}: numbers differ:\n  staged {na}\n  fresh  {nb}"
                ));
            }
            let (n, max) = pixel_diff(&pa, &pb);
            let (n0, max0) = pixel_diff(&pb, &pc);
            lines.push(format!(
                "{t}: staged/fresh {n} values (max {max}), fresh/fresh {n0} (max {max0})"
            ));
            if max > max0 {
                bad.push(format!("{what} at {t}: {n} channel values differ (max {max}); two fresh players {n0} (max {max0})"));
            }
        }
        c.close();
        eprintln!("{what}: {}", lines.join("; "));
        let errors = b.errors.lock().unwrap();
        assert!(
            errors.is_empty(),
            "fresh player: {} validation errors, the first: {}",
            errors.len(),
            errors[0]
        );
        drop(errors);
        std::mem::replace(&mut playing, b).close();
        tp = l.times[0];
    }
    let errors = a.errors.lock().unwrap();
    assert!(
        errors.is_empty(),
        "staging player: {} validation errors, the first: {}",
        errors.len(),
        errors[0]
    );
    drop(errors);
    a.close();
    playing.close();
    assert!(
        bad.is_empty(),
        "{} differences:\n{}",
        bad.len(),
        bad.join("\n")
    );
    eprintln!(
        "every staged load of another map equals its fresh load, the playing ones undisturbed"
    );
}
