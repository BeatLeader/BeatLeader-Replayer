//! A replay's map from the viewer's CustomLevels folder before the network: folders named by the hash first, then
//! each by its SongCore hash, cached per folder name in local-hashes.json
//! ({<root path, lower case>: {folderHashes, hashFolders}}).

use std::path::{Path, PathBuf};

use bsr_shell_core::json::Json;
use bsr_shell_library::customlevels::{normalize_replay_hash, search_order, step, HashCache, Step};

use crate::background::Task;

#[derive(Clone, Debug, Default)]
pub struct Found {
    pub dir: Option<PathBuf>,
    pub attempted: bool,
    pub folders: usize,
    pub hashed: usize,
    pub from_cache: bool,
    pub ms: f64,
}

/// `cache_file` None: in memory only (--no-save).
pub(crate) fn spawn_find(root: PathBuf, hash: String, cache_file: Option<PathBuf>) -> Task<Found> {
    Task::spawn(move || find(&root, &hash, cache_file.as_deref()))
}

fn cache_key(root: &Path) -> String {
    root.display().to_string().to_lowercase()
}

/// The root's folders (name, path), sorted so runs repeat.
fn folders(root: &Path) -> Option<Vec<(String, PathBuf)>> {
    let mut dirs: Vec<(String, PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    dirs.sort_by(|a, b| a.0.cmp(&b.0));
    Some(dirs)
}

/// Every root's cache, as the file holds it.
fn read_caches(cache_file: Option<&Path>) -> Json {
    cache_file
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| bsr_shell_core::json::parse(&t).ok())
        .filter(|j| matches!(j, Json::Obj(_)))
        .unwrap_or(Json::Obj(Vec::new()))
}

fn level_hash(dir: &Path) -> Option<String> {
    let read = |name: &str| crate::load::find_file(dir, name).and_then(|p| std::fs::read(p).ok());
    let info = read("Info.dat")?;
    bsr_shell_library::songcore::level_hash(&info, &mut |name| read(name))
}

fn find(root: &Path, hash: &str, cache_file: Option<&Path>) -> Found {
    let started = std::time::Instant::now();
    let mut out = Found::default();
    let target = normalize_replay_hash(hash);
    if target.is_empty() {
        return out;
    }
    let Some(dirs) = folders(root) else {
        return out;
    };
    out.attempted = true;
    out.folders = dirs.len();
    let key = cache_key(root);
    let mut caches = read_caches(cache_file);
    let mut cache = HashCache::from_json(caches.get(&key));
    let lower: Vec<String> = dirs.iter().map(|d| d.0.to_lowercase()).collect();
    cache.prune(&|n| lower.iter().any(|l| l == n));
    let by_name = |n: &str| lower.iter().position(|l| l == n);
    let mut found = cache
        .folder_of(&target)
        .and_then(by_name)
        .map(|i| dirs[i].1.clone());
    out.from_cache = found.is_some();
    if found.is_none() {
        let names: Vec<String> = dirs.iter().map(|d| d.0.clone()).collect();
        for i in search_order(&names, &target) {
            match step(&cache, &lower[i], &target) {
                Step::Found => {
                    found = Some(dirs[i].1.clone());
                    break;
                }
                Step::Skip => {}
                Step::Hash => {
                    let dir = &dirs[i].1;
                    let Some(h) = level_hash(dir) else {
                        continue;
                    };
                    out.hashed += 1;
                    cache.set(&lower[i], &h);
                    if h == target {
                        found = Some(dir.clone());
                        break;
                    }
                }
            }
        }
    }
    if cache.dirty {
        if let (Some(p), Json::Obj(o)) = (cache_file, &mut caches) {
            bsr_shell_core::json::obj_set(o, &key, cache.to_json());
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, caches.stringify());
        }
    }
    out.dir = found;
    out.ms = started.elapsed().as_secs_f64() * 1000.0;
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    /// Removes the test's root on drop: a failed assertion still cleans up, so no
    /// later run inherits this one's folders or cache.
    struct Root(PathBuf);

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn finds_maps_by_hash() {
        // Beside the test binary, in the target folder; the random suffix keeps two
        // runs apart even when a PID is reused while an earlier run's folder lingers.
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "bsr-customlevels-test-{}-{}",
                std::process::id(),
                fastrand::u64(..)
            ));
        let _root = Root(root.clone());
        let cache = root.join("local-hashes.json");
        let levels = root.join("CustomLevels");
        let map = |name: &str, song: &str| {
            let d = levels.join(name);
            std::fs::create_dir_all(&d).unwrap();
            let info = format!(
                r#"{{"_version":"2.0.0","_songName":"{song}","_difficultyBeatmapSets":[{{"_beatmapCharacteristicName":"Standard","_difficultyBeatmaps":[{{"_difficulty":"Easy","_beatmapFilename":"Easy.dat"}}]}}]}}"#
            );
            std::fs::write(d.join("Info.dat"), &info).unwrap();
            std::fs::write(
                d.join("Easy.dat"),
                format!(r#"{{"_notes":[],"_song":"{song}"}}"#),
            )
            .unwrap();
            let read = |n: &str| std::fs::read(d.join(n)).ok();
            bsr_shell_library::songcore::level_hash(info.as_bytes(), &mut |n| read(n)).unwrap()
        };
        let a = map("1a (A - x)", "A");
        let b = map("1b (B - y)", "B");
        let c = map("zz", "C");
        std::fs::rename(
            levels.join("zz"),
            levels.join(format!("{} (C)", c.to_uppercase())),
        )
        .unwrap();
        let f = super::find(&levels, &b, Some(&cache));
        assert!(
            f.attempted && f.dir.as_deref() == Some(levels.join("1b (B - y)").as_path()),
            "{f:?}"
        );
        assert_eq!((f.folders, f.from_cache), (3, false));
        // The folder named by the hash: found without hashing.
        let f = super::find(
            &levels,
            &format!("custom_level_{}", c.to_uppercase()),
            Some(&cache),
        );
        assert!(f.dir.is_some() && f.hashed == 0, "{f:?}");
        let f = super::find(&levels, &b, Some(&cache));
        assert!(f.from_cache && f.hashed == 0, "{f:?}");
        let f = super::find(&levels, &a, Some(&cache));
        assert!(f.dir.is_some(), "{f:?}");
        // Not there: the named folder, never hashed yet, is hashed once; then everything comes from the cache.
        let f = super::find(
            &levels,
            "ffffffffffffffffffffffffffffffffffffffff",
            Some(&cache),
        );
        assert!(f.attempted && f.dir.is_none() && f.hashed <= 1, "{f:?}");
        let f = super::find(
            &levels,
            "ffffffffffffffffffffffffffffffffffffffff",
            Some(&cache),
        );
        assert!(f.attempted && f.dir.is_none() && f.hashed == 0, "{f:?}");
        assert!(!super::find(&levels, "short", None).attempted);
    }
}
