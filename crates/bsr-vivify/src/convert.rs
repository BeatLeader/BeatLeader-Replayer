//! A map's bundles -> a Vivify pack ([`crate::pack`]), in two steps: [`begin`] converts everything from the Windows
//! bundle and lists the passes whose DXBC translation failed ([`Conversion::android_wanted`]); [`Conversion::finish`]
//! converts those from the Android bundle's GLSL, if given, and writes the pack. [`convert`] does both.
//!
//! LZMA has no random access: the Windows bundle is decoded up to its texture / mesh streams (`.resS`), the Android
//! bundle up to its serialized files; a VideoClip's `.resource` after them is decoded only when a prefab plays it.

use std::collections::BTreeMap;

use crate::pack::{PackTables, PackWriter, Request};
use crate::scene::{build, finish_tables, Builder, Pending};
use crate::{bundle, keep_drawable, AssetBundle};

/// The Windows half of a conversion.
pub struct Conversion {
    win: AssetBundle,
    out: PackTables,
    writer: PackWriter,
    pending: Vec<Pending>,
    shaders: Option<String>,
    timings: BTreeMap<String, f64>,
}

/// Converts the Windows bundle; `now` is a millisecond clock for the pack's `stats.timings`.
pub fn begin(win: &[u8], req: &Request, now: &dyn Fn() -> f64) -> Result<Conversion, String> {
    let mut timings: BTreeMap<String, f64> = BTreeMap::new();
    let mut last = now();
    let mut lap = |timings: &mut BTreeMap<String, f64>, name: &str| {
        let t = now();
        *timings.entry(name.to_string()).or_default() += t - last;
        last = t;
    };
    let wb = bundle::Bundle::parse_nodes(win, &keep_drawable).map_err(|e| format!("Windows bundle: {e}"))?;
    lap(&mut timings, "windowsLzma");
    let mut wab = AssetBundle::from_bundle(wb, &keep_drawable).map_err(|e| format!("Windows bundle: {e}"))?;
    lap(&mut timings, "windowsTables");
    let (mut out, mut writer, pending, video_streams) = {
        let mut b = Builder::new(&wab, None, now);
        b.shaders = req.shaders.clone();
        b.game_version = req.game_version.clone();
        b.defer_glsl = true;
        b.switch_keywords = crate::scene::switch_keywords(&wab, &req.keywords);
        b.engine_switches = crate::scene::engine_switches(&wab, &req.prefabs);
        b.pixel_lights = req.pixel_lights;
        build(&mut b, &req.prefabs, &req.materials, &req.textures);
        lap(&mut timings, "build");
        timings.insert("dxbc".into(), b.dxbc_ms);
        timings.insert("animation".into(), b.anim_ms);
        timings.insert("crunch".into(), b.crunch_ms);
        timings.insert("text".into(), b.text_ms);
        let Builder { out, writer, pending, video_streams, .. } = b;
        (out, writer, pending, video_streams)
    };
    // the VideoPlayers' clips: the bundle's decode resumes to its end (only when a prefab plays a video)
    if !video_streams.is_empty() {
        match wab.bundle.complete_from(win) {
            Ok(()) => {
                for (vi, source, offset, size) in &video_streams {
                    let bytes = wab.bundle.resource(source).and_then(|d| d.get(*offset as usize..(*offset + *size) as usize));
                    match bytes {
                        Some(d) => {
                            out.videos[*vi].data = writer.blob(d);
                            out.stats.videos += 1;
                        }
                        None => out.log.push(format!("video {:?}: {source} has no bytes {offset}+{size}", out.videos[*vi].name)),
                    }
                }
            }
            Err(e) => out.log.push(format!("videos: Windows bundle: {e}")),
        }
        lap(&mut timings, "video");
    }
    Ok(Conversion { win: wab, out, writer, pending, shaders: req.shaders.clone(), timings })
}

impl Conversion {
    /// The passes whose Windows program failed and that the Android bundle's GLSL may draw.
    pub fn android_wanted(&self) -> usize {
        self.pending.len()
    }

    /// The waiting passes from `android` (decoded only when some pass waits), the tables' last steps, the pack.
    pub fn finish(self, android: Option<&[u8]>, now: &dyn Fn() -> f64) -> Vec<u8> {
        let Conversion { win, out, writer, pending, shaders, mut timings } = self;
        let t0 = now();
        let mut b = Builder::new(&win, android, now);
        b.out = out;
        b.writer = writer;
        b.shaders = shaders;
        b.out.android = android.is_some();
        b.resolve_pending(pending);
        finish_tables(&mut b.out);
        timings.insert("convert".into(), b.convert_ms);
        if let Some((lzma, tables)) = b.android_ms {
            timings.insert("androidLzma".into(), lzma);
            timings.insert("androidTables".into(), tables);
        }
        timings.insert("finish".into(), now() - t0);
        b.out.windows_crc = win.bundle.complete.then(|| crate::crc32(&win.bundle.data));
        b.out.stats.timings = timings;
        let Builder { out, writer, .. } = b;
        writer.finish(&out)
    }
}

pub fn convert(win: &[u8], android: Option<&[u8]>, req: &Request, now: &dyn Fn() -> f64) -> Result<Vec<u8>, String> {
    Ok(begin(win, req, now)?.finish(android, now))
}
