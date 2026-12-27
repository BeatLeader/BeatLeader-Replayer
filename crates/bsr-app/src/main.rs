#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Every printed line also goes to the log file: these shadow std's println! / eprintln! in the modules declared below.
macro_rules! println {
    () => {
        $crate::applog::line($crate::applog::Stream::Stdout, format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::applog::line($crate::applog::Stream::Stdout, format_args!($($arg)*))
    };
}

macro_rules! eprintln {
    () => {
        $crate::applog::line($crate::applog::Stream::Stderr, format_args!(""))
    };
    ($($arg:tt)*) => {
        $crate::applog::line($crate::applog::Stream::Stderr, format_args!($($arg)*))
    };
}

mod account;
mod app;
mod applog;
mod audio;
mod background;
mod bytes;
mod cli;
mod data;
mod gpu;
mod integration;
#[cfg(feature = "libm-math")]
mod libm_math;
mod live;
mod load;
mod local_maps;
mod net;
mod overlay;
mod platform;
mod render;
mod shell;
mod store;
mod ui;
mod vivify;

use bsr_video as video;
use integration::single_instance;

fn main() {
    app::PROCESS_START.get_or_init(std::time::Instant::now);
    applog::init();
    shell::install_panic_hook();
    // The app decodes Vivify's VideoPlayer clips, so the engine makes their RenderTextures (off by default natively).
    bsr_engine::vivify::video::set_video_targets(true);
    #[cfg(feature = "libm-math")]
    println!(
        "{}",
        serde_json::json!({"event": "libmMath", "linked": libm_math::check()})
    );
    let launch = match cli::parse() {
        Ok(launch) => launch,
        Err(e) => {
            eprintln!("bsr-app: {e}");
            std::process::exit(2);
        }
    };
    if let Some(command) = launch.assoc_command {
        std::process::exit(integration::file_associations::run_command(
            command,
            launch.instance_name.as_deref(),
        ));
    }
    if !platform::TRAITS.system_keeps_one_instance
        && !launch.new_instance
        && !launch.offscreen
        && !launch.dump_settings
        && (launch.instance_name.is_some() || !launch.automated)
    {
        let name = &launch.instance_name;
        match single_instance::claim(name.as_deref(), &launch.requests, launch.forwardable) {
            single_instance::Claim::Primary => println!(
                "{}",
                serde_json::json!({"event": "instance", "primary": true, "name": name})
            ),
            single_instance::Claim::Forwarded(pid) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "instance", "forwardedTo": pid, "requests": launch.requests.len().max(1), "name": name})
                );
                return;
            }
            single_instance::Claim::Alone(why) => println!(
                "{}",
                serde_json::json!({"event": "instance", "alone": why, "name": name})
            ),
        }
    }
    if !launch.dump_settings {
        println!(
            "{}",
            serde_json::json!({"event": "shaderCompiler", "dxc": launch.dxc, "vulkan": launch.vulkan})
        );
    }
    let result = if let Some(spec) = launch.render.clone() {
        shell::run_render(launch, spec)
    } else if launch.offscreen || launch.dump_settings {
        shell::run_offscreen(launch)
    } else {
        applog::print_aside();
        shell::run_window(launch)
    };
    if let Err(e) = &result {
        eprintln!("bsr-app: {e}");
    }
    applog::flush();
    if result.is_err() {
        std::process::exit(1);
    }
}
