use std::time::{Duration, Instant};

use bsr_shell_core::json::Json;

use super::{apply_no_indirect_draws, limits, report};
use crate::app::App;
use crate::cli::Launch;
use crate::{gpu, platform};

const FRAME_SLEEP: Duration = Duration::from_millis(16);
const LONGEST_RUN: Duration = Duration::from_secs(600);

pub(crate) fn run_offscreen(launch: Launch) -> Result<(), String> {
    let system_gpu = platform::SystemGpu::hold();
    let (gpu, _) = gpu::open(None, limits(&launch), launch.vulkan, launch.dxc.as_deref())?;
    apply_no_indirect_draws(&launch);
    system_gpu.offscreen_opened(&gpu);
    let mut app = App::new(gpu, launch.size.0, launch.size.1, launch.opts.clone())?;
    if launch.dump_settings {
        println!(
            "{}",
            Json::Obj(app.settings.effective().to_vec()).stringify()
        );
        app.audio.finish();
        app.net.finish();
        return Ok(());
    }
    let started = Instant::now();
    while !app.exit {
        app.frame(launch.size.0, launch.size.1);
        // No vsync offscreen: ~60 Hz so the clocks and budgets see a frame's time.
        std::thread::sleep(FRAME_SLEEP);
        if started.elapsed().as_secs() > LONGEST_RUN.as_secs() {
            eprintln!("offscreen: 10 minutes, stopping");
            break;
        }
    }
    report::finish(&mut app, &launch, None);
    app.net.finish();
    Ok(())
}
