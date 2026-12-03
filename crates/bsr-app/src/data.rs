//! Game-derived data file names (web/data.js, read at build time): the exe asks for exactly the files it was built
//! with. `--data-dir <web>` reads a web folder's files instead (development).

use std::path::{Path, PathBuf};

const DATA_JS: &str = include_str!("../../../web/data.js");

pub const CLASSIC: &str = "classic";
/// The classic stage's pack (not game-derived), embedded in the exe.
pub const CLASSIC_PACK: &[u8] = include_bytes!("../../../web/assets/classic.bsenv.gz");

pub struct Data {
    json: serde_json::Value,
    dir: Option<PathBuf>,
}

pub enum Location {
    Url(String),
    File(PathBuf),
}

impl Data {
    pub fn new(dir: Option<PathBuf>) -> Data {
        let start = DATA_JS.find("export const DATA = ").expect("data.js: DATA")
            + "export const DATA = ".len();
        let text = DATA_JS[start..].trim_end().trim_end_matches(';');
        Data {
            json: serde_json::from_str(text).expect("data.js: its JSON"),
            dir,
        }
    }

    /// An environment scene's pack (unknown: weave).
    pub fn pack_of(&self, scene: &str) -> String {
        self.json["scenes"]
            .get(scene)
            .and_then(|v| v.as_str())
            .unwrap_or("weave")
            .to_owned()
    }

    fn locate(&self, name: &str, local: &Path) -> Location {
        match &self.dir {
            Some(dir) => Location::File(dir.join(local)),
            None => Location::Url(bsr_shell::sources::data_url(name)),
        }
    }

    pub fn has_pack(&self, pack: &str) -> bool {
        self.json["packs"].get(pack).is_some_and(|v| v.is_string())
    }

    pub fn pack(&self, pack: &str) -> Option<Location> {
        let name = self.json["packs"].get(pack)?.as_str()?;
        Some(self.locate(name, &Path::new("envs").join(format!("{pack}.bsenv.gz"))))
    }

    /// The classic pack in the `--data-dir` folder; None: the embedded copy.
    pub fn classic_file(&self) -> Option<PathBuf> {
        self.dir
            .as_ref()
            .map(|d| d.join("assets").join("classic.bsenv.gz"))
    }

    pub fn objects(&self) -> Location {
        self.locate(
            self.json["objects"].as_str().unwrap(),
            Path::new("objects.bsobj.gz"),
        )
    }

    pub fn sfx(&self) -> Location {
        self.locate(
            self.json["sfx"].as_str().unwrap(),
            Path::new("gameclips.bssfx.gz"),
        )
    }
}
