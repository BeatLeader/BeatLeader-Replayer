use crate::animation::Dither;
use clap::error::ErrorKind;
use clap::{Arg, CommandFactory, Parser, ValueEnum};
use std::path::PathBuf;
use std::str::FromStr;

const USAGE: &str = "bsr-preview --module <library> --preset <file> (--out <file.gif> | --swing --png-dir <dir>) [--objects <objects.bsobj(.gz)>] [--size WxH] [--frames N] [--delay cs] [--turns N] [--warmup s] [--substeps N] [--samples 1|4] [--supersample N] [--hand right|left] [--elevation deg] [--fov deg] [--margin f] [--zoom f] [--center frame0|sweep] [--background <png>] [--png-dir <dir>] [--dither ordered|none] [--still | --swing]";

#[derive(Debug)]
pub(crate) struct Options {
    pub(crate) module: PathBuf,
    pub(crate) preset: PathBuf,
    pub(crate) out: PathBuf,
    pub(crate) objects: Option<PathBuf>,
    pub(crate) png_dir: Option<PathBuf>,
    pub(crate) background: Option<PathBuf>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) frames: u32,
    pub(crate) delay: u16,
    pub(crate) turns: f32,
    pub(crate) warmup: f32,
    pub(crate) substeps: u32,
    pub(crate) samples: u32,
    pub(crate) supersample: u32,
    pub(crate) hand: usize,
    pub(crate) elevation: Option<f32>,
    pub(crate) fov: f32,
    pub(crate) margin: f32,
    pub(crate) zoom: f32,
    pub(crate) center: Center,
    pub(crate) dither: Dither,
    pub(crate) mode: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    Turntable,
    Still,
    /// A Saber preset swung down and up, seen from the side; `--out` is optional.
    Swing,
}

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub(crate) enum Center {
    Frame0,
    Sweep,
}

#[derive(Clone, Copy, ValueEnum)]
enum Hand {
    Left = 0,
    Right = 1,
}

#[derive(Parser)]
#[command(
    override_usage = USAGE,
    args_override_self = true,
    mut_args = values_as_given
)]
struct Arguments {
    #[arg(long, value_parser = PathBuf::from_str)]
    module: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str)]
    preset: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str)]
    out: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str)]
    objects: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str)]
    png_dir: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str)]
    background: Option<PathBuf>,
    #[arg(long, value_parser = size, default_value = "480x270")]
    size: (u32, u32),
    #[arg(long, value_parser = u32::from_str, default_value_t = 30)]
    frames: u32,
    #[arg(long, value_parser = u16::from_str, default_value_t = 3)]
    delay: u16,
    #[arg(long, default_value_t = 1.0)]
    turns: f32,
    #[arg(long, default_value_t = 1.0)]
    warmup: f32,
    #[arg(long, value_parser = u32::from_str)]
    substeps: Option<u32>,
    #[arg(long, value_parser = u32::from_str, default_value_t = 4)]
    samples: u32,
    #[arg(long, value_parser = u32::from_str, default_value_t = 1)]
    supersample: u32,
    #[arg(long, value_enum, default_value_t = Hand::Right)]
    hand: Hand,
    #[arg(long)]
    elevation: Option<f32>,
    #[arg(long, default_value_t = 40.0)]
    fov: f32,
    #[arg(long)]
    margin: Option<f32>,
    #[arg(long, default_value_t = 1.3)]
    zoom: f32,
    #[arg(long, value_enum, default_value_t = Center::Frame0)]
    center: Center,
    #[arg(long, value_enum, default_value_t = Dither::Ordered)]
    dither: Dither,
    #[arg(long, conflicts_with = "swing")]
    still: bool,
    #[arg(long)]
    swing: bool,
}

/// A value is the argument after its switch, whatever it starts with (`--elevation -10`).
fn values_as_given(arg: Arg) -> Arg {
    let takes_value = arg.get_action().takes_values();
    arg.allow_hyphen_values(takes_value)
}

fn size(value: &str) -> Result<(u32, u32), String> {
    let (width, height) = value
        .split_once('x')
        .ok_or_else(|| format!("WxH, not {value}"))?;
    let number = |n: &str| n.parse().map_err(|_| format!("not a number: {n}"));
    Ok((number(width)?, number(height)?))
}

pub(crate) fn parse(args: &[String]) -> Result<Options, clap::Error> {
    Arguments::try_parse_from(args)?
        .resolve()
        .map_err(|message| Arguments::command().error(ErrorKind::ValueValidation, message))
}

impl Arguments {
    fn resolve(self) -> Result<Options, String> {
        let swing = self.swing;
        let out_optional = swing && self.png_dir.is_some();
        let options = Options {
            module: required("--module", self.module, false)?,
            preset: required("--preset", self.preset, false)?,
            out: required("--out", self.out, out_optional)?,
            objects: self.objects,
            png_dir: self.png_dir,
            background: self.background,
            width: self.size.0,
            height: self.size.1,
            frames: self.frames,
            delay: self.delay,
            turns: self.turns,
            warmup: self.warmup,
            // the swing's module runs at 100 Hz: a step per centisecond of the frame delay
            substeps: self.substeps.unwrap_or(if swing {
                u32::from(self.delay).clamp(1, 16)
            } else {
                3
            }),
            samples: self.samples,
            supersample: self.supersample,
            hand: self.hand as usize,
            elevation: self.elevation,
            fov: self.fov,
            margin: self.margin.unwrap_or(if swing { 0.05 } else { 0.08 }),
            zoom: self.zoom,
            center: self.center,
            dither: self.dither,
            mode: match (self.still, swing) {
                (true, _) => Mode::Still,
                (_, true) => Mode::Swing,
                _ => Mode::Turntable,
            },
        };
        options.check()?;
        Ok(options)
    }
}

fn required(name: &str, path: Option<PathBuf>, optional: bool) -> Result<PathBuf, String> {
    let path = path.unwrap_or_default();
    if path.as_os_str().is_empty() && !optional {
        return Err(format!("{name} is required"));
    }
    Ok(path)
}

impl Options {
    fn check(&self) -> Result<(), String> {
        let checks = [
            (
                "--size",
                (16..=4096).contains(&self.width) && (16..=4096).contains(&self.height),
            ),
            ("--frames", (1..=1000).contains(&self.frames)),
            ("--delay", self.delay >= 1),
            (
                "--turns",
                self.turns.is_finite() && self.turns.abs() <= 16.0,
            ),
            ("--warmup", (0.0..=60.0).contains(&self.warmup)),
            ("--substeps", (1..=16).contains(&self.substeps)),
            ("--samples", self.samples == 1 || self.samples == 4),
            ("--supersample", (1..=4).contains(&self.supersample)),
            (
                "--elevation",
                self.elevation.is_none_or(|e| (-89.0..=89.0).contains(&e)),
            ),
            ("--fov", (5.0..=120.0).contains(&self.fov)),
            ("--margin", (0.0..0.9).contains(&self.margin)),
            ("--zoom", (0.25..=4.0).contains(&self.zoom)),
        ];
        match checks.iter().find(|c| !c.1) {
            Some((name, _)) => Err(format!("{name} out of range")),
            None => Ok(()),
        }
    }
}
