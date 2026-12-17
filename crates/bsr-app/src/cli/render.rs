//! `--render` with its frame rate, bitrate and codec, or with `--clip`, `--crop` and `--clip-size` for a WebP or a GIF:
//! the replay offscreen into the file, then the process ends.

use std::path::{Path, PathBuf};

use super::switches::Switches;
use super::Launch;
use crate::audio::OutputKind;
use crate::render::{ClipFormat, ClipSpec, Quality, RenderSpec, VideoCodec};

const DEFAULT_FPS: u32 = 60;
const WHOLE_VIEW: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

/// `--clip` only with `--render` of a .webp or a .gif, `--crop` and `--clip-size` only with `--clip`.
pub(super) fn check_switches(switches: &Switches) -> Result<(), String> {
    if switches.clip.is_some() {
        let Some(out) = &switches.render else {
            return Err("--clip makes --render's file a WebP or a GIF: give --render too".into());
        };
        if ClipFormat::of_path(Path::new(out)).is_none() {
            return Err("--clip: --render's file is a .webp or a .gif".into());
        }
    }
    if (switches.crop.is_some() || switches.clip_size.is_some()) && switches.clip.is_none() {
        return Err("--crop and --clip-size shape a --clip".into());
    }
    Ok(())
}

/// Even sides, as NV12 needs.
fn even(size: (u32, u32)) -> (u32, u32) {
    (size.0.max(2) & !1, size.1.max(2) & !1)
}

/// The render of frames `size` (even) that the switches ask for; a clip is half the crop's pixels unless
/// `--clip-size` says.
fn render_spec(out: PathBuf, size: (u32, u32), switches: &Switches) -> RenderSpec {
    let fps = switches.render_fps.unwrap_or(DEFAULT_FPS);
    let bitrate = switches
        .render_bitrate
        .unwrap_or_else(|| Quality::High.effective_bitrate(None, size.0, size.1, fps));
    let clip = switches.clip.map(|(from, until)| {
        let crop = switches.crop.unwrap_or(WHOLE_VIEW);
        let half =
            |fraction: f64, side: u32| ((fraction * side as f64 / 2.0).round() as u32).max(1);
        ClipSpec {
            from,
            until,
            crop,
            size: switches.clip_size.unwrap_or_else(|| {
                (
                    half(crop[2] - crop[0], size.0),
                    half(crop[3] - crop[1], size.1),
                )
            }),
            format: ClipFormat::of_path(&out).unwrap_or_default(),
        }
    });
    RenderSpec {
        out,
        fps,
        bitrate,
        codec: switches.render_codec.unwrap_or(VideoCodec::H264),
        clip,
    }
}

impl Launch {
    /// An offscreen run on the render's own clock, in the user's settings (read only) under the render's page layer.
    pub(super) fn set_render(&mut self, out: PathBuf, switches: &Switches) {
        self.size = even(self.size);
        self.render = Some(render_spec(out, self.size, switches));
        self.offscreen = true;
        self.automated = true;
        let opts = &mut self.opts;
        opts.render = true;
        opts.audio = Some(OutputKind::Render);
        opts.no_save = true;
        opts.play = true;
        opts.set.extend(crate::render::page_layer());
    }

    /// Over the page query: the whole replay and song before playing; no held time; a clip plays from its start.
    pub(super) fn render_query(&mut self) -> Result<(), String> {
        if self.opts.held.is_some() || self.opts.bench.is_some() {
            return Err("--render plays the replay: no ?t= or ?bench=".into());
        }
        if self.opts.source.is_none() {
            return Err("--render: no replay given".into());
        }
        self.opts.whole = true;
        if let Some(clip) = self.render.as_ref().and_then(|r| r.clip) {
            self.opts.start_time = clip.from;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::cli::switch_error;
    use crate::load::Source;

    fn switches(line: &[&str]) -> Result<Switches, String> {
        Switches::try_parse_from(line).map_err(|e| switch_error(&e))
    }

    fn launch(line: &[&str]) -> Launch {
        Launch::from_switches(&switches(line).unwrap())
    }

    #[test]
    fn clip_switches_need_what_they_shape() {
        let checked = |line: &[&str]| check_switches(&switches(line).unwrap());
        assert_eq!(
            checked(&["--clip=1,2"]).unwrap_err(),
            "--clip makes --render's file a WebP or a GIF: give --render too"
        );
        assert_eq!(
            checked(&["--render=a.mp4", "--clip=1,2"]).unwrap_err(),
            "--clip: --render's file is a .webp or a .gif"
        );
        for line in [
            &["--render=a.gif", "--crop=0,0,1,1"][..],
            &["--clip-size=10x10"],
        ] {
            assert_eq!(
                checked(line).unwrap_err(),
                "--crop and --clip-size shape a --clip"
            );
        }
        assert!(checked(&["--render=a.mp4"]).is_ok());
        assert!(checked(&[
            "--render=a.gif",
            "--clip=1,2",
            "--crop=0,0,0.5,0.5",
            "--clip-size=100x50"
        ])
        .is_ok());
        assert!(checked(&[]).is_ok());
    }

    #[test]
    fn render_values_are_checked() {
        for (switch, error) in [
            ("--render-fps=0", "--render-fps: 1-240"),
            ("--render-fps=241", "--render-fps: 1-240"),
            ("--render-bitrate=99", "--render-bitrate: 100-1000000 kbps"),
            (
                "--render-bitrate=fast",
                "--render-bitrate: 100-1000000 kbps",
            ),
            ("--render-codec=vp9", "--render-codec: h264, hevc or av1"),
            ("--render-codec=H264", "--render-codec: h264, hevc or av1"),
            ("--clip=2,1", "--clip: 0 <= FROM < UNTIL"),
            ("--clip=-1,1", "--clip: 0 <= FROM < UNTIL"),
            ("--clip=1", "--clip FROM,UNTIL"),
            (
                "--crop=0.5,0,0.4,1",
                "--crop X0,Y0,X1,Y1: fractions of the view, X0 < X1, Y0 < Y1",
            ),
            (
                "--crop=0,0,1",
                "--crop X0,Y0,X1,Y1: fractions of the view, X0 < X1, Y0 < Y1",
            ),
            (
                "--crop=0,0,1,1.5",
                "--crop X0,Y0,X1,Y1: fractions of the view, X0 < X1, Y0 < Y1",
            ),
            ("--clip-size=0x10", "--clip-size: 1-65535 a side"),
            ("--clip-size=70000x10", "--clip-size: 1-65535 a side"),
        ] {
            assert_eq!(
                switches(&[switch]).err().as_deref(),
                Some(error),
                "{switch}"
            );
        }
        let s = switches(&["--render-fps=240", "--render-bitrate=100", "--clip=0,0.5"]).unwrap();
        assert_eq!(
            (s.render_fps, s.render_bitrate, s.clip),
            (Some(240), Some(100_000), Some((0.0, 0.5)))
        );
        for codec in VideoCodec::ALL {
            let given = format!("--render-codec={}", codec.id());
            assert_eq!(
                switches(&[given.as_str()]).unwrap().render_codec,
                Some(codec)
            );
        }
    }

    #[test]
    fn a_video_render_is_offscreen_on_its_own_clock() {
        let video = launch(&["--render=out.mp4", "--size=1279x721", "--render-fps=30"]);
        let spec = video.render.as_ref().unwrap();
        assert_eq!(video.size, (1278, 720));
        assert_eq!(spec.out, PathBuf::from("out.mp4"));
        assert_eq!(spec.fps, 30);
        assert_eq!(spec.bitrate, Quality::High.bitrate(1278, 720, 30).unwrap());
        assert_eq!(spec.codec, VideoCodec::H264);
        assert!(spec.clip.is_none());
        assert!(video.offscreen && video.automated);
        let opts = &video.opts;
        assert!(opts.render && opts.no_save && opts.play);
        assert!(matches!(opts.audio, Some(OutputKind::Render)));
        assert!(opts.set.ends_with(&crate::render::page_layer()));
        let given = launch(&[
            "--render=out.mp4",
            "--render-bitrate=8000",
            "--render-codec=av1",
        ]);
        let given = given.render.unwrap();
        assert_eq!((given.bitrate, given.codec), (8_000_000, VideoCodec::Av1));
        let plain = launch(&[]);
        assert!(plain.render.is_none() && !plain.opts.render);
    }

    #[test]
    fn a_clip_is_half_its_crop_unless_sized() {
        let clip = |line: &[&str]| launch(line).render.unwrap().clip.unwrap();
        let half = clip(&[
            "--render=c.gif",
            "--size=1920x1080",
            "--clip=1.5,4",
            "--crop=0.25,0,0.75,0.5",
        ]);
        assert_eq!(
            half,
            ClipSpec {
                from: 1.5,
                until: 4.0,
                crop: [0.25, 0.0, 0.75, 0.5],
                size: (480, 270),
                format: ClipFormat::Gif,
            }
        );
        let whole = clip(&["--render=c.gif", "--size=3x3", "--clip=0,1"]);
        assert_eq!((whole.crop, whole.size), (WHOLE_VIEW, (1, 1)));
        let sized = clip(&["--render=c.WEBP", "--clip=0,1", "--clip-size=320x200"]);
        assert_eq!((sized.size, sized.format), ((320, 200), ClipFormat::Webp));
    }

    #[test]
    fn a_render_plays_a_replay_from_the_start_of_its_clip() {
        let mut launch = launch(&["--render=c.gif", "--clip=12.5,14"]);
        assert_eq!(
            launch.render_query().unwrap_err(),
            "--render: no replay given"
        );
        launch.opts.source = Some(Source::Link(
            "https://replay.beatleader.com/?scoreId=1".into(),
        ));
        launch.render_query().unwrap();
        assert!(launch.opts.whole);
        assert_eq!(launch.opts.start_time, 12.5);
        launch.opts.held = Some(3.0);
        assert_eq!(
            launch.render_query().unwrap_err(),
            "--render plays the replay: no ?t= or ?bench="
        );
    }
}
