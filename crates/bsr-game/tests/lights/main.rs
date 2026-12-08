//! Light show tests over the pcref web-parity catalog and the packs in web\envs: no NaN
mod catalog;
mod pcref;
mod pcref_chroma;

use std::io::Read;
use std::path::{Path, PathBuf};

use bsr_format::bsor::{self, Replay};
use bsr_format::package::MapFiles;
use bsr_format::zip::read_zip;
use bsr_format::LoadedMap;
use bsr_game::lights::LightFrame;
use serde::Deserialize;

const CATALOG: &str = r"D:\bsq-perf\pcref\webparity\catalog.json";
const MAPS: &str = r"D:\bsq-perf\pcref\webparity\maps";

#[derive(Deserialize, Clone)]
#[allow(dead_code)]
struct CatalogEntry {
    env: String,
    glb: String,
    category: String,
    hash: String,
    difficulty: String,
    characteristic: String,
    #[serde(rename = "replayFile")]
    replay_file: String,
    #[serde(rename = "beatleaderScoreId")]
    score_id: u64,
    #[serde(rename = "durationSeconds")]
    duration: f64,
}

fn catalog() -> Option<Vec<CatalogEntry>> {
    let bytes = std::fs::read(CATALOG).ok()?;
    Some(serde_json::from_slice(&bytes).expect("catalog.json"))
}

fn packs_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/envs")
}

fn pack_bytes(env: &str) -> Option<Vec<u8>> {
    let dir = packs_dir();
    if let Ok(b) = std::fs::read(dir.join(format!("{env}.bsenv"))) {
        return Some(b);
    }
    let gz = std::fs::read(dir.join(format!("{env}.bsenv.gz"))).ok()?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(&gz[..])
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

fn load(e: &CatalogEntry) -> Option<(LoadedMap, Replay)> {
    let data = std::fs::read(Path::new(MAPS).join(format!("{}.zip", e.hash))).ok()?;
    let files = MapFiles::from_entries(read_zip(&data).expect("zip"));
    let map = files
        .load(&e.characteristic, &e.difficulty)
        .expect("map")
        .expect("complete");
    let replay = bsor::decode(&std::fs::read(&e.replay_file).ok()?).expect("bsor");
    Some((map, replay))
}

fn finite(f: &LightFrame) -> Result<(), String> {
    let c4 = |c: &[f32; 4]| c.iter().all(|x| x.is_finite());
    if let Some(i) = f.id_colors.iter().position(|c| !c4(c)) {
        return Err(format!("id {i} {:?}", f.id_colors[i]));
    }
    if let Some(i) = f.units.iter().position(|u| !c4(&u.color)) {
        return Err(format!("unit {i} {:?}", f.units[i]));
    }
    if let Some(i) = f
        .transforms
        .iter()
        .position(|t| !t.is_finite() || (t.rotation.length() - 1.0).abs() > 1e-3)
    {
        return Err(format!("transform {i} {:?}", f.transforms[i]));
    }
    if let Some(i) = f.fx.iter().position(|v| !c4(v)) {
        return Err(format!("fx {i} {:?}", f.fx[i]));
    }
    if f.dir_lights
        .iter()
        .any(|s| !s.color.iter().all(|x| x.is_finite()) || !s.radius.is_finite())
    {
        return Err(format!("dir lights {:?}", f.dir_lights));
    }
    if !f
        .probe_bake_ids
        .iter()
        .chain(f.lightmap_bake_ids.iter())
        .all(c4)
    {
        return Err(format!(
            "bake ids {:?} {:?}",
            f.probe_bake_ids, f.lightmap_bake_ids
        ));
    }
    if f.background_tint
        .is_some_and(|t| !t.iter().all(|x| x.is_finite()))
    {
        return Err(format!("tint {:?}", f.background_tint));
    }
    Ok(())
}
