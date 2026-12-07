//! The game-derived data files by content-hashed name, from shared/data.json embedded at build time: the exe asks for
//! exactly the files it was built with. `--data-dir <web>` reads a web folder's files instead (development).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bsr_shell_core::environment::Scenes;
use bsr_shell_core::json::Json;
use serde::de::Deserializer;
use serde::Deserialize;
use serde_json::Value;

const DATA_JSON: &str = include_str!("../../../shared/data.json");

pub const CLASSIC: &str = "classic";
/// The classic stage's pack (not game-derived), built by build.rs.
pub const CLASSIC_PACK: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/classic.bsenv.gz"));

#[derive(Default, Deserialize)]
#[serde(default)]
struct Manifest {
    /// Pack -> file name.
    #[serde(deserialize_with = "strings")]
    packs: HashMap<String, String>,
    #[serde(deserialize_with = "crate::net::json::opt_string")]
    objects: Option<String>,
    #[serde(deserialize_with = "crate::net::json::opt_string")]
    sfx: Option<String>,
}

/// An object's string values; anything else is left out.
fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Object(o) => o
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_owned())))
            .collect(),
        _ => HashMap::new(),
    })
}

pub struct Data {
    manifest: Manifest,
    scenes: Scenes,
    dir: Option<PathBuf>,
}

pub enum Location {
    Url(String),
    File(PathBuf),
}

impl Data {
    pub fn new(dir: Option<PathBuf>) -> Data {
        let value: Value = serde_json::from_str(DATA_JSON).expect("shared/data.json");
        let data = bsr_shell_core::json::parse(DATA_JSON).expect("shared/data.json");
        Data {
            manifest: crate::net::json::from_value(value),
            scenes: Scenes::from_json(data.get("scenes").unwrap_or(&Json::Null)),
            dir,
        }
    }

    /// Environment scene -> pack.
    pub fn scenes(&self) -> &Scenes {
        &self.scenes
    }

    pub fn pack_of(&self, scene: &str) -> String {
        self.scenes.pack_of(Some(scene)).to_owned()
    }

    fn locate(&self, name: &str, local: &Path) -> Location {
        match &self.dir {
            Some(dir) => Location::File(dir.join(local)),
            None => Location::Url(bsr_shell_core::sources::data_url(name)),
        }
    }

    pub fn has_pack(&self, pack: &str) -> bool {
        self.manifest.packs.contains_key(pack)
    }

    pub fn pack(&self, pack: &str) -> Option<Location> {
        let name = self.manifest.packs.get(pack)?;
        Some(self.locate(name, &Path::new("envs").join(format!("{pack}.bsenv.gz"))))
    }

    pub fn objects(&self) -> Location {
        self.locate(
            self.manifest.objects.as_deref().unwrap(),
            Path::new("objects.bsobj.gz"),
        )
    }

    pub fn sfx(&self) -> Location {
        self.locate(
            self.manifest.sfx.as_deref().unwrap(),
            Path::new("gameclips.bssfx.gz"),
        )
    }
}
