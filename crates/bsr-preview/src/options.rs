use crate::animation::Dither;
use std::path::PathBuf;

pub(crate) const USAGE: &str = "usage: bsr-preview --module <library> --preset <file> (--out <file.gif> | --swing --png-dir <dir>) [--objects <objects.bsobj(.gz)>] [--size WxH] [--frames N] [--delay cs] [--turns N] [--warmup s] [--substeps N] [--samples 1|4] [--supersample N] [--hand right|left] [--elevation deg] [--fov deg] [--margin f] [--zoom f] [--center frame0|sweep] [--background <png>] [--png-dir <dir>] [--dither ordered|none] [--still | --swing]";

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
    pub(crate) still: bool,
    /// A Saber preset swung down and up, seen from the side; `--out` is optional.
    pub(crate) swing: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Center {
    Frame0,
    Sweep,
}

pub(crate) fn parse(args: &[String]) -> Result<Options, String> {
    fn num<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
        v.parse().map_err(|_| format!("{name}: not a number: {v}"))
    }
    let mut o = Options {
        module: PathBuf::new(),
        preset: PathBuf::new(),
        out: PathBuf::new(),
        objects: None,
        png_dir: None,
        background: None,
        width: 480,
        height: 270,
        frames: 30,
        delay: 3,
        turns: 1.0,
        warmup: 1.0,
        substeps: 3,
        samples: 4,
        supersample: 1,
        hand: 1,
        elevation: None,
        fov: 40.0,
        margin: 0.08,
        zoom: 1.3,
        center: Center::Frame0,
        dither: Dither::Ordered,
        still: false,
        swing: false,
    };
    let (mut substeps, mut margin) = (None, None);
    let mut it = args.iter().skip(1);
    while let Some(name) = it.next() {
        match name.as_str() {
            "--still" => {
                o.still = true;
                continue;
            }
            "--swing" => {
                o.swing = true;
                continue;
            }
            _ => {}
        }
        let v = it.next().ok_or_else(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--module" => o.module = v.into(),
            "--preset" => o.preset = v.into(),
            "--out" => o.out = v.into(),
            "--objects" => o.objects = Some(v.into()),
            "--png-dir" => o.png_dir = Some(v.into()),
            "--background" => o.background = Some(v.into()),
            "--size" => {
                let (w, h) = v
                    .split_once('x')
                    .ok_or_else(|| format!("--size: WxH, not {v}"))?;
                (o.width, o.height) = (num(name, w)?, num(name, h)?);
            }
            "--dither" => {
                o.dither = match v.as_str() {
                    "ordered" => Dither::Ordered,
                    "none" => Dither::None,
                    _ => return Err(format!("--dither: ordered or none, not {v}")),
                }
            }
            "--center" => {
                o.center = match v.as_str() {
                    "frame0" => Center::Frame0,
                    "sweep" => Center::Sweep,
                    _ => return Err(format!("--center: frame0 or sweep, not {v}")),
                }
            }
            "--hand" => {
                o.hand = match v.as_str() {
                    "left" => 0,
                    "right" => 1,
                    _ => return Err(format!("--hand: right or left, not {v}")),
                }
            }
            "--frames" => o.frames = num(name, v)?,
            "--delay" => o.delay = num(name, v)?,
            "--turns" => o.turns = num(name, v)?,
            "--warmup" => o.warmup = num(name, v)?,
            "--substeps" => substeps = Some(num(name, v)?),
            "--samples" => o.samples = num(name, v)?,
            "--supersample" => o.supersample = num(name, v)?,
            "--elevation" => o.elevation = Some(num(name, v)?),
            "--fov" => o.fov = num(name, v)?,
            "--margin" => margin = Some(num(name, v)?),
            "--zoom" => o.zoom = num(name, v)?,
            _ => return Err(format!("unknown argument {name}")),
        }
    }
    // the swing's module runs at 100 Hz: a step per centisecond of the frame delay
    o.substeps = substeps.unwrap_or(if o.swing {
        u32::from(o.delay).clamp(1, 16)
    } else {
        3
    });
    o.margin = margin.unwrap_or(if o.swing { 0.05 } else { 0.08 });
    let out_optional = o.swing && o.png_dir.is_some();
    for (name, p) in [
        ("--module", &o.module),
        ("--preset", &o.preset),
        ("--out", &o.out),
    ] {
        if p.as_os_str().is_empty() && !(name == "--out" && out_optional) {
            return Err(format!("{name} is required"));
        }
    }
    if o.still && o.swing {
        return Err("--still or --swing, not both".into());
    }
    let checks = [
        (
            "--size",
            (16..=4096).contains(&o.width) && (16..=4096).contains(&o.height),
        ),
        ("--frames", (1..=1000).contains(&o.frames)),
        ("--delay", o.delay >= 1),
        ("--turns", o.turns.is_finite() && o.turns.abs() <= 16.0),
        ("--warmup", (0.0..=60.0).contains(&o.warmup)),
        ("--substeps", (1..=16).contains(&o.substeps)),
        ("--samples", o.samples == 1 || o.samples == 4),
        ("--supersample", (1..=4).contains(&o.supersample)),
        (
            "--elevation",
            o.elevation.is_none_or(|e| (-89.0..=89.0).contains(&e)),
        ),
        ("--fov", (5.0..=120.0).contains(&o.fov)),
        ("--margin", (0.0..0.9).contains(&o.margin)),
        ("--zoom", (0.25..=4.0).contains(&o.zoom)),
    ];
    if let Some((name, _)) = checks.iter().find(|c| !c.1) {
        return Err(format!("{name} out of range"));
    }
    Ok(o)
}
