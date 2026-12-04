//! Vivify: the session's request, the bundles in search order (the map's files, the local folder, the map folder
//! mirror, BeatLeader's mirror by CRC; only when the mirror holds none of the map's bundles: the repository, then the
//! map's BeatSaver zip), the conversion on its own thread (the Android bundle fetched only when a pass's Windows
//! program fails), then vivify_step slices until it draws.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

use bsr_player::Player;
use bsr_shell_core::sources;
use serde::Deserialize;
use serde_json::Value;

use crate::net::{json, Cache, Net, Reply};

/// One upload slice per frame, ms.
const STEP_MS: f64 = 8.0;
/// What `vivify_step` answers once the content draws.
const STEP_DRAWS: u32 = 2;

/// News from the conversion thread.
enum Msg {
    AndroidWanted(usize),
    Pack(Vec<u8>, f64),
    Failed(String),
}

#[derive(Debug)]
enum Fetch {
    Mirror,
    MirrorCrc,
    RepoInfo,
    Repo,
    Zip(Vec<String>),
}

/// Where a bundle is looked for, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Search {
    MapFiles,
    Folder,
    Mirror,
    MirrorByCrc,
    Repository,
    Zip,
    Missing,
}

impl Search {
    fn next(self) -> Search {
        match self {
            Search::MapFiles => Search::Folder,
            Search::Folder => Search::Mirror,
            Search::Mirror => Search::MirrorByCrc,
            Search::MirrorByCrc => Search::Repository,
            Search::Repository => Search::Zip,
            Search::Zip | Search::Missing => Search::Missing,
        }
    }
}

enum Stage {
    Bundle {
        name: &'static str,
        crc: Option<u64>,
        search: Search,
        /// Where the Windows bundle came from, while the Android one is looked for.
        other: Option<String>,
    },
    Converting,
    Stepping,
    Done,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RepositoryInfo {
    #[serde(deserialize_with = "json::opt_string")]
    download_url: Option<String>,
}

pub struct VivifyLoad {
    /// bsr-vivify's conversion request.
    request: Value,
    stage: Stage,
    pending: Option<(u64, Fetch)>,
    folder_url: Option<String>,
    local: Option<PathBuf>,
    cover_zips: Vec<String>,
    zip: Option<Vec<u8>>,
    pub from: Vec<(String, String)>,
    windows_from: Option<String>,
    rx: Option<Receiver<Msg>>,
    android_tx: Option<Sender<Option<Vec<u8>>>>,
    android_wanted: Option<usize>,
    pub error: Option<String>,
    pub marks: Vec<(String, f64)>,
    pub convert_ms: f64,
    /// The converted pack holds TextMeshPro text.
    has_text: bool,
    started_at: Instant,
}

impl VivifyLoad {
    /// The session's Vivify (None: the played difficulty requires none). `game_version`: the replay's.
    pub fn open(
        player: &Player,
        game_version: Option<&str>,
        folder_url: Option<String>,
        local: Option<PathBuf>,
        cover_zips: Vec<String>,
    ) -> Option<VivifyLoad> {
        let text = player.vivify_request();
        if text == "null" {
            return None;
        }
        let mut v: Value = serde_json::from_str(&text).ok()?;
        let mut request = v["request"].take();
        request["game_version"] = game_version.map_or(Value::Null, |g| Value::String(g.to_owned()));
        let crc = request["windows_crc"].as_u64();
        Some(VivifyLoad {
            request,
            stage: Stage::Bundle {
                name: sources::VIVIFY_WINDOWS,
                crc,
                search: Search::MapFiles,
                other: None,
            },
            pending: None,
            folder_url,
            local,
            cover_zips,
            zip: None,
            from: Vec::new(),
            windows_from: None,
            rx: None,
            android_tx: None,
            android_wanted: None,
            error: None,
            marks: Vec::new(),
            convert_ms: 0.0,
            has_text: true,
            started_at: Instant::now(),
        })
    }

    pub fn done(&self) -> bool {
        matches!(self.stage, Stage::Done)
    }

    fn mark(&mut self, name: &str) {
        self.marks.push((
            name.to_owned(),
            self.started_at.elapsed().as_secs_f64() * 1000.0,
        ));
    }

    fn fail(&mut self, e: &str) {
        eprintln!("Vivify: {e}");
        self.error = Some(e.to_owned());
        self.stage = Stage::Done;
    }

    /// The bundle found (Some(bytes)) or missing everywhere (None): the next stage.
    fn found(&mut self, bytes: Option<Vec<u8>>, from: &str) {
        let Stage::Bundle { name, .. } = self.stage else {
            return;
        };
        if bytes.is_some() {
            self.from.push((name.to_owned(), from.to_owned()));
        }
        if name == sources::VIVIFY_WINDOWS {
            let Some(windows) = bytes else {
                self.fail(&format!(
                    "no {name} (map files, mirror, repository by CRC {:?})",
                    self.request["windows_crc"]
                ));
                return;
            };
            self.windows_from = Some(from.to_owned());
            self.mark("vivifyBundles");
            self.convert(windows);
        } else {
            if bytes.is_none() {
                eprintln!(
                    "Vivify: no {name}: {:?} pass(es) whose DXBC translation fails draw nothing",
                    self.android_wanted
                );
            }
            if let Some(tx) = self.android_tx.take() {
                let _ = tx.send(bytes);
            }
            self.stage = Stage::Converting;
        }
    }

    fn convert(&mut self, windows: Vec<u8>) {
        let request = self.request.clone();
        let (tx, rx) = channel();
        let (android_tx, android_rx) = channel::<Option<Vec<u8>>>();
        std::thread::Builder::new()
            .name("vivify".into())
            .spawn(move || {
                let t = Instant::now();
                let now = move || t.elapsed().as_secs_f64() * 1000.0;
                let req: bsr_vivify::pack::Request = match serde_json::from_value(request) {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx.send(Msg::Failed(format!("request: {e}")));
                        return;
                    }
                };
                let conversion = match bsr_vivify::convert::begin(&windows, &req, &now) {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = tx.send(Msg::Failed(e));
                        return;
                    }
                };
                drop(windows);
                let android = if conversion.android_wanted() > 0 {
                    let _ = tx.send(Msg::AndroidWanted(conversion.android_wanted()));
                    android_rx.recv().ok().flatten()
                } else {
                    None
                };
                let pack = conversion.finish(android.as_deref(), &now);
                let _ = tx.send(Msg::Pack(pack, now()));
            })
            .expect("the Vivify thread");
        self.rx = Some(rx);
        self.android_tx = Some(android_tx);
        self.stage = Stage::Converting;
    }

    fn next_search(&mut self) {
        if let Stage::Bundle { search, .. } = &mut self.stage {
            *search = search.next();
        }
    }

    /// The synchronous sources at once, a request otherwise.
    fn search(&mut self, player: &mut Player, net: &mut Net) {
        loop {
            let Stage::Bundle {
                name,
                crc,
                search,
                ref other,
            } = self.stage
            else {
                return;
            };
            let other = other.clone();
            if self.pending.is_some() {
                return;
            }
            match search {
                Search::MapFiles => {
                    if let Some(own) = player.map_extra_file(name) {
                        return self.found(Some(own), "map");
                    }
                }
                Search::Folder => {
                    if let Some(p) = self
                        .local
                        .as_ref()
                        .and_then(|d| crate::load::find_file(d, name))
                    {
                        if let Ok(bytes) = std::fs::read(p) {
                            return self.found(Some(bytes), "folder");
                        }
                    }
                }
                Search::Mirror => {
                    if let Some(f) = &self.folder_url {
                        let r = net.get(&format!("{f}{name}"), Cache::Immutable, false);
                        self.pending = Some((r, Fetch::Mirror));
                        self.next_search();
                        return;
                    }
                }
                Search::MirrorByCrc => {
                    if let Some(c) = crc {
                        let r = net.get(
                            &sources::vivify_mirror_bundle(c as u32),
                            Cache::Immutable,
                            false,
                        );
                        self.pending = Some((r, Fetch::MirrorCrc));
                        self.next_search();
                        return;
                    }
                }
                Search::Repository => {
                    // Once the mirror holds one bundle of the map it holds everything there is.
                    if other.as_deref().is_some_and(|o| o.starts_with("mirror")) {
                        return self.found(None, "");
                    }
                    if let Some(c) = crc {
                        let r = net.get(
                            &sources::vivify_repository_info(c as u32),
                            Cache::Mutable,
                            false,
                        );
                        self.pending = Some((r, Fetch::RepoInfo));
                        self.next_search();
                        return;
                    }
                }
                Search::Zip => return self.search_zip(net, name),
                Search::Missing => return self.found(None, ""),
            }
            self.next_search();
        }
    }

    /// The map's zip: the one at hand, else the cover zips in turn.
    fn search_zip(&mut self, net: &mut Net, name: &str) {
        if self.folder_url.is_none() {
            return self.found(None, "");
        }
        if let Some(zip) = &self.zip {
            let entry = bsr_format::zip::read_zip(zip).ok().and_then(|es| {
                es.into_iter()
                    .find(|e| e.name.eq_ignore_ascii_case(name))
                    .map(|e| e.data)
            });
            let ok = entry.is_some();
            return self.found(entry, if ok { "beatsaver zip" } else { "" });
        }
        let mut zips = self.cover_zips.clone();
        if zips.is_empty() {
            return self.found(None, "");
        }
        let url = zips.remove(0);
        let r = net.get(&url, Cache::Immutable, false);
        self.pending = Some((r, Fetch::Zip(zips)));
    }

    /// A reply for this load (`false`: not this one's).
    pub fn on_reply(&mut self, player: &mut Player, net: &mut Net, reply: &Reply) -> bool {
        let Some((id, _)) = &self.pending else {
            return false;
        };
        if *id != reply.id {
            return false;
        }
        let (_, fetch) = self.pending.take().unwrap();
        let body = reply.result.as_ref().ok();
        match fetch {
            Fetch::Mirror => {
                if let Some(b) = body {
                    self.found(Some(b.clone()), "mirror");
                }
            }
            Fetch::MirrorCrc => {
                if let Some(b) = body {
                    self.found(Some(b.clone()), "mirror by CRC");
                }
            }
            Fetch::RepoInfo => {
                let url = body
                    .and_then(|b| json::parse::<RepositoryInfo>(b))
                    .and_then(|info| info.download_url);
                if let Some(u) = url {
                    let r = net.get(&u, Cache::Immutable, false);
                    self.pending = Some((r, Fetch::Repo));
                    return true;
                }
            }
            Fetch::Repo => {
                if let Some(b) = body {
                    self.found(Some(b.clone()), "repository");
                }
            }
            Fetch::Zip(mut rest) => match body {
                Some(b) => {
                    self.zip = Some(b.clone());
                }
                None if !rest.is_empty() => {
                    let url = rest.remove(0);
                    let r = net.get(&url, Cache::Immutable, false);
                    self.pending = Some((r, Fetch::Zip(rest)));
                    return true;
                }
                None => {
                    self.found(None, "");
                    return true;
                }
            },
        }
        self.search(player, net);
        true
    }

    /// Per frame: the search, the conversion's news, the upload slices. True once it draws (or failed).
    pub fn tick(&mut self, player: &mut Player, net: &mut Net) -> bool {
        match self.stage {
            Stage::Bundle { .. } => self.search(player, net),
            Stage::Converting => self.conversion_news(player, net),
            Stage::Stepping => match player.vivify_step(STEP_MS) {
                Ok(STEP_DRAWS) => {
                    self.mark("vivifyReady");
                    self.stage = Stage::Done;
                }
                Ok(_) => {}
                Err(e) => self.fail(&e.0),
            },
            Stage::Done => {}
        }
        self.done()
    }

    fn conversion_news(&mut self, player: &mut Player, net: &mut Net) {
        let msgs: Vec<Msg> = self
            .rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for m in msgs {
            match m {
                Msg::AndroidWanted(n) => {
                    self.android_wanted = Some(n);
                    let other = self.windows_from.clone();
                    let crc = self.request["android_crc"].as_u64();
                    self.stage = Stage::Bundle {
                        name: sources::VIVIFY_ANDROID,
                        crc,
                        search: Search::MapFiles,
                        other,
                    };
                    self.search(player, net);
                }
                Msg::Pack(pack, ms) => {
                    self.convert_ms = ms;
                    self.mark("vivifyConverted");
                    self.has_text = pack_has_text(&pack);
                    match player.vivify_begin(pack) {
                        Ok(()) => self.stage = Stage::Stepping,
                        Err(e) => self.fail(&e.0),
                    }
                }
                Msg::Failed(e) => self.fail(&e),
            }
        }
    }

    /// (TextMeshPro text drawn for this load's replay, the pack holds text); None until it draws.
    pub fn content(&self) -> Option<(bool, bool)> {
        (self.done() && self.error.is_none()).then(|| {
            (
                bsr_vivify::pack::text_drawn(self.request["game_version"].as_str()),
                self.has_text,
            )
        })
    }
}

/// Whether the prefabs section holds a renderer of kind "text". The layout: magic (8 bytes), version (u32 LE), the
/// header's length (u32 LE), the header's JSON ({sections: {name: {offset, len}}}), the data from the next 16-byte
/// boundary. A pack that does not read: true (converted again rather than kept).
fn pack_has_text(pack: &[u8]) -> bool {
    let read = || -> Option<bool> {
        let len = u32::from_le_bytes(pack.get(12..16)?.try_into().ok()?) as usize;
        let head: Value = serde_json::from_slice(pack.get(16..16 + len)?).ok()?;
        let Some(blob) = head["sections"].get("prefabs") else {
            return Some(false);
        };
        let at = (16 + len).div_ceil(16) * 16 + blob["offset"].as_u64()? as usize;
        let n = blob["len"].as_u64()? as usize;
        let bytes = pack.get(at..at + n)?;
        Some(bytes.windows(13).any(|w| w == b"\"kind\":\"text\""))
    };
    read().unwrap_or(true)
}

/// Whether the content converted for (text drawn, has text) draws the same for a replay of `version`.
pub fn content_fits(content: Option<(bool, bool)>, version: Option<&str>) -> bool {
    content.is_some_and(|(drawn, has_text)| {
        !has_text || drawn == bsr_vivify::pack::text_drawn(version)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pack's layout with a prefabs section holding `prefabs`.
    fn pack(prefabs: &str) -> Vec<u8> {
        let head = format!(
            "{{\"sections\":{{\"prefabs\":{{\"offset\":0,\"len\":{}}}}}}}",
            prefabs.len()
        );
        let mut b = b"BSRVIVPK".to_vec();
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&(head.len() as u32).to_le_bytes());
        b.extend_from_slice(head.as_bytes());
        while !b.len().is_multiple_of(16) {
            b.push(0);
        }
        b.extend_from_slice(prefabs.as_bytes());
        b
    }

    #[test]
    fn packs_with_text() {
        assert!(pack_has_text(&pack("[{\"kind\":\"text\",\"x\":1}]")));
        assert!(!pack_has_text(&pack("[{\"kind\":\"mesh\"}]")));
        assert!(pack_has_text(b"BSRVIVPK"));
        // No text: kept for any replay; text: only for the same game version's text gate.
        assert!(content_fits(Some((true, false)), Some("1.44.1_1")));
        assert!(!content_fits(Some((true, true)), Some("1.44.1_1")));
        assert!(content_fits(Some((false, true)), Some("1.44.1_1")));
        assert!(!content_fits(None, None));
    }
}
