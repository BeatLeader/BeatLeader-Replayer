use std::io::Cursor;
use std::path::Path;

use bsr_format::zip::read_zip;
use bsr_game::audio::spectrogram::{Spectrogram, NUM_SAMPLES};
use serde_json::Value;

const WEBPARITY: &str = r"D:\bsq-perf\pcref\webparity";
const PROBE: &str = r"cmp\w8-panic2-noodle-spec-20261023-181004\probe";
const MAP_HASH: &str = "11AD1A6BD8CEB3F439F86B76A9B19731AB780251";

fn decode(bytes: &[u8]) -> (Vec<f32>, f32) {
    let mut r = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes)).expect("ogg");
    let channels = r.ident_hdr.audio_channels as usize;
    let rate = r.ident_hdr.audio_sample_rate as f32;
    let mut pcm = Vec::new();
    while let Some(packet) = r.read_dec_packet_itl().expect("vorbis packet") {
        pcm.extend(packet.iter().step_by(channels).map(|&s| s as f32 / 32768.0));
    }
    (pcm, rate)
}

#[test]
fn spectrogram_vs_game() {
    let probe = Path::new(WEBPARITY).join(PROBE);
    let Ok(steps) = std::fs::read(probe.join("fixedsteps.json")) else {
        return;
    };
    let Ok(zip) = std::fs::read(
        Path::new(WEBPARITY)
            .join("maps")
            .join(format!("{MAP_HASH}.zip")),
    ) else {
        return;
    };
    let steps: Value = serde_json::from_slice(&steps).unwrap();
    let frames: Vec<f32> = steps["frames"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_f64)
        .map(|x| x as f32)
        .collect();
    let entries = read_zip(&zip).unwrap();
    let song = entries
        .iter()
        .find(|e| e.name.ends_with(".egg") || e.name.ends_with(".ogg"))
        .expect("song entry");
    let (pcm, rate) = decode(&song.data);
    println!(
        "song {} Hz, {:.1} s; {} frames",
        rate,
        pcm.len() as f32 / rate,
        frames.len()
    );
    let mut spec = Spectrogram::new();
    spec.set_pcm(pcm, rate, true);
    let mut dumps: Vec<_> = std::fs::read_dir(&probe)
        .unwrap()
        .flatten()
        .map(|d| d.path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("freeze-")
        })
        .collect();
    dumps.sort();
    let mut checked = 0;
    for d in dumps {
        let v: Value = serde_json::from_slice(&std::fs::read(&d).unwrap()).unwrap();
        let t: f32 = v["songTime"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| v["songTime"].as_f64().map(|x| x as f32))
            .unwrap();
        let Some(game) =
            v["components"]["BasicSpectrogramData"][0]["fields"]["_processedSamples"].as_array()
        else {
            continue;
        };
        let game: Vec<f32> = game
            .iter()
            .map(|x| x.as_f64().unwrap_or(f64::NAN) as f32)
            .collect();
        // the frame crossing the freeze reads the paused AudioSource
        let ours = *spec.at_paused(t, &frames, 1.0, Some(t));
        let diffs: Vec<f32> = ours.iter().zip(&game).map(|(a, b)| (a - b).abs()).collect();
        let mean = diffs.iter().sum::<f32>() / NUM_SAMPLES as f32;
        let max = diffs.iter().copied().fold(0.0, f32::max);
        println!(
            "t {t:.3}: mean |d| {mean:.4}, max {max:.4}; ours[0..6] {:?} game {:?}",
            &ours[..6],
            &game[..6]
        );
        assert!(
            mean < 0.05,
            "ProcessedSamples at {t} off by {mean} on average"
        );
        checked += 1;
    }
    assert!(checked > 0);
}
