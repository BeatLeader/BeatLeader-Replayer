use clap::{Arg, Parser};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Debug, Parser)]
#[command(args_override_self = true, mut_args = values_as_given)]
pub struct Options {
    #[arg(long, default_value = "frame.png")]
    pub out: String,
    #[arg(long = "w", value_parser = u32::from_str, default_value_t = 1280)]
    pub width: u32,
    #[arg(long = "h", value_parser = u32::from_str, default_value_t = 720)]
    pub height: u32,
    #[arg(long, default_value_t = 0.5)]
    pub time: f32,
    #[arg(long, value_parser = u32::from_str)]
    pub freeze_frames: Option<u32>,
    #[arg(long, value_parser = PathBuf::from_str, requires = "map")]
    pub replay: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str, requires = "replay")]
    pub map: Option<PathBuf>,
    #[arg(long)]
    pub default_limits: bool,
    #[arg(long)]
    pub probe_bake: Option<f32>,
    #[arg(long)]
    pub no_env: bool,
    #[arg(long, value_parser = PathBuf::from_str)]
    pub pack: Option<PathBuf>,
    #[arg(long, value_parser = PathBuf::from_str, default_value = "web/objects.bsobj.gz")]
    pub objects: PathBuf,
    #[arg(long)]
    pub no_debris: bool,
    #[arg(long)]
    pub no_trails: bool,
    #[arg(long)]
    pub no_vivify: bool,
    #[arg(long)]
    pub vivify_prime_all: bool,
    #[arg(long)]
    pub vivify_shaders: Option<String>,
    #[arg(long)]
    pub effects_bench: Option<f64>,
    #[arg(long)]
    pub vivify_bench: Option<f64>,
    #[arg(long, default_value_t = 2)]
    pub sweeps: usize,
    #[arg(long)]
    pub bench: Option<f64>,
    /// x,y,z,yaw,pitch (degrees)
    #[arg(long, value_parser = pose)]
    pub pose: Option<[f32; 5]>,
    #[arg(long)]
    pub fov: Option<f32>,
    #[arg(long)]
    pub alpha_out: bool,
}

impl Options {
    pub fn from_args(args: impl IntoIterator<Item = String>) -> Options {
        Options::try_parse_from(args).unwrap_or_else(|error| {
            if error.use_stderr() {
                // bad arguments end the run like every other failure of the tool: a panic
                panic!("{error}");
            }
            error.exit()
        })
    }
}

/// A value is the argument after its switch, whatever it starts with (`--time -1`).
fn values_as_given(arg: Arg) -> Arg {
    let takes_value = arg.get_action().takes_values();
    arg.allow_hyphen_values(takes_value)
}

fn pose(spec: &str) -> Result<[f32; 5], &'static str> {
    let values = spec
        .split(',')
        .map(|x| x.trim().parse())
        .collect::<Result<Vec<f32>, _>>()
        .map_err(|_| "x,y,z,yaw,pitch")?;
    values
        .get(..5)
        .and_then(|first| first.try_into().ok())
        .ok_or("x,y,z,yaw,pitch")
}
