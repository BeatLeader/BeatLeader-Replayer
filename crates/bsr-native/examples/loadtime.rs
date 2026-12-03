//! Diagnostics: load_env cost per environment (pack parse, scene, pipelines) and the pipeline / module counts.
use bsr_engine::{gpu, Gpu, Renderer};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let gpu = pollster::block_on(Gpu::new(gpu::instance(), None)).expect("gpu");
    let mut r = Renderer::new(&gpu.device, &gpu.queue, wgpu::TextureFormat::Rgba8UnormSrgb);
    for name in &args[1..] {
        let gz = std::fs::read(format!("web/envs/{name}.bsenv.gz")).unwrap();
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&gz[..]), &mut raw).unwrap();
        let t = std::time::Instant::now();
        let stats = r.load_env(&gpu.device, &gpu.queue, &raw).unwrap();
        let t_load = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        r.load_env(&gpu.device, &gpu.queue, &raw).unwrap();
        let t_again = t.elapsed().as_secs_f64() * 1000.0;
        println!("{name}: load_env {t_load:.0} ms, again (pipelines cached) {t_again:.0} ms, pipelines {} {:?}", stats.pipelines, r.pipeline_counts());
    }
}
