//! The disk cache's cap: least recently used files go first, and only plain files directly inside the cache folder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::SystemTime;

use super::shared::Shared;

/// (name, bytes, last use)
type Entry = (String, u64, SystemTime);

/// Over the cap: names to remove, least recently used first and never one in use, until under 90 % of the cap.
fn plan_eviction(entries: &[Entry], cap: u64, in_use: &HashSet<String>) -> Vec<String> {
    let total: u64 = entries.iter().map(|e| e.1).sum();
    if cap == 0 || total <= cap {
        return Vec::new();
    }
    let target = cap / 10 * 9;
    let mut order: Vec<&Entry> = entries.iter().collect();
    order.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    let mut left = total;
    let mut out = Vec::new();
    for e in order {
        if left <= target {
            break;
        }
        if in_use.contains(&e.0) {
            continue;
        }
        left -= e.1;
        out.push(e.0.clone());
    }
    out
}

/// A symbolic link, a junction or any other reparse point (metadata not followed).
fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink() || crate::platform::is_reparse_point(meta)
}

/// The canonical cache root when it is a real folder, not a link; None refuses every removal.
fn eviction_root(dir: &Path) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(dir).ok()?;
    if !meta.is_dir() || is_link(&meta) {
        return None;
    }
    std::fs::canonicalize(dir).ok()
}

/// The path to remove only when `name` is a bare name of a plain file (not a link) directly inside `root`.
fn evictable(root: &Path, name: &str) -> Option<PathBuf> {
    let mut parts = Path::new(name).components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    ) || name.contains(['/', '\\', ':'])
    {
        return None;
    }
    let path = root.join(name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || is_link(&meta) {
        return None;
    }
    let canon = std::fs::canonicalize(&path).ok()?;
    (canon.parent() == Some(root)).then_some(canon)
}

pub(super) fn evict(shared: &Shared) -> Option<(usize, u64, u64)> {
    let dir = shared.dir.as_ref()?;
    let result = evict_dir(
        dir,
        shared.cap.load(Ordering::Relaxed),
        &shared.in_use.lock().unwrap().clone(),
        shared.dry.load(Ordering::Relaxed),
    );
    shared.written.store(0, Ordering::Relaxed);
    result
}

/// One pass over the finished files (`.part` files are writes in flight): (files, bytes) removed (dry: planned) and
/// the folder's total before.
fn evict_dir(
    dir: &Path,
    cap: u64,
    in_use: &HashSet<String>,
    dry: bool,
) -> Option<(usize, u64, u64)> {
    let Some(root) = eviction_root(dir) else {
        println!(
            "{}",
            serde_json::json!({"event": "cacheEvictRefused", "dir": dir.display().to_string(), "why": "not a real folder (missing, a link, a junction or another reparse point)"})
        );
        return None;
    };
    let entries: Vec<Entry> = std::fs::read_dir(&root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let m = std::fs::symlink_metadata(e.path()).ok()?;
            (m.is_file() && !is_link(&m) && !name.contains(".part"))
                .then(|| (name, m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
        })
        .collect();
    let total: u64 = entries.iter().map(|e| e.1).sum();
    let plan = plan_eviction(&entries, cap, in_use);
    let mut bytes = 0;
    let mut files = 0;
    for name in &plan {
        let Some(e) = entries.iter().find(|e| e.0 == *name) else {
            continue;
        };
        let Some(path) = evictable(&root, name) else {
            println!(
                "{}",
                serde_json::json!({"event": "cacheEvictKept", "name": name, "why": "the guard refused it"})
            );
            continue;
        };
        if dry || std::fs::remove_file(&path).is_ok() {
            bytes += e.1;
            files += 1;
            let age =
                e.2.duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
            println!(
                "{}",
                serde_json::json!({"event": "cacheEvicted", "name": name, "bytes": e.1, "lastUse": age, "dry": dry})
            );
        }
    }
    Some((files, bytes, total))
}

#[cfg(test)]
mod plan_tests {
    use super::plan_eviction;
    use std::collections::HashSet;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn least_recently_used_first_never_in_use() {
        let t = |s: u64| UNIX_EPOCH + Duration::from_secs(s);
        let e = vec![
            ("a".to_owned(), 400, t(30)),
            ("b".to_owned(), 300, t(10)),
            ("c".to_owned(), 300, t(20)),
            ("d".to_owned(), 100, t(5)),
        ];
        assert!(plan_eviction(&e, 1100, &HashSet::new()).is_empty());
        // 1100 over a cap of 1000: down to 900, oldest first.
        assert_eq!(plan_eviction(&e, 1000, &HashSet::new()), vec!["d", "b"]);
        let used: HashSet<String> = ["b".to_owned()].into();
        assert_eq!(plan_eviction(&e, 1000, &used), vec!["d", "c"]);
        let all: HashSet<String> = e.iter().map(|x| x.0.clone()).collect();
        assert!(plan_eviction(&e, 100, &all).is_empty());
        assert!(plan_eviction(&e, 0, &HashSet::new()).is_empty());
    }
}

#[cfg(test)]
mod guard_tests {
    use super::{evict_dir, evictable, eviction_root};
    use std::collections::HashSet;
    use std::path::PathBuf;

    /// Beside the test binary, unique per run.
    fn fresh(tag: &str) -> PathBuf {
        let base = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "bsr-evict-test-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    /// Only what the guard would allow; nothing is removed.
    #[test]
    fn guard_stays_inside_the_root() {
        let base = fresh("guard");
        let root_dir = base.join("cache");
        let outside = base.join("outside");
        std::fs::create_dir_all(root_dir.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root_dir.join("a.bin"), b"a").unwrap();
        std::fs::write(outside.join("b.bin"), b"b").unwrap();
        let root = eviction_root(&root_dir).unwrap();
        assert!(evictable(&root, "a.bin").is_some());
        for bad in [
            "../outside/b.bin",
            "..\\outside\\b.bin",
            "..",
            ".",
            "sub",
            "missing.bin",
            "sub/../a.bin",
            "C:b.bin",
        ] {
            assert!(evictable(&root, bad).is_none(), "{bad}");
        }
        let abs = outside.join("b.bin").display().to_string();
        assert!(evictable(&root, &abs).is_none(), "{abs}");
        let link = base.join("cache-junction");
        match crate::platform::make_directory_junction(&link, &outside) {
            None => {}
            Some(false) => println!("mklink /J unavailable: the junction cases skipped"),
            Some(true) => {
                assert!(eviction_root(&link).is_none(), "a junction root");
                let inner = root_dir.join("j");
                if crate::platform::make_directory_junction(&inner, &outside) == Some(true) {
                    assert!(evictable(&root, "j").is_none(), "a junction inside");
                }
            }
        }
        assert!(outside.join("b.bin").is_file());
    }

    /// Removes files: runs only with BSR_EVICT_TEST_ROOT naming a fresh throwaway folder.
    #[test]
    fn evicts_only_inside_the_root() {
        let Ok(base) = std::env::var("BSR_EVICT_TEST_ROOT") else {
            println!("BSR_EVICT_TEST_ROOT not set: the removal case skipped");
            return;
        };
        let base = PathBuf::from(base);
        let root_dir = base.join("cache");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let t = |s: u64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + s);
        for (name, size, at) in [
            ("old1", 300, 1),
            ("old2", 300, 2),
            ("used", 300, 0),
            ("new", 300, 9),
        ] {
            let p = root_dir.join(name);
            std::fs::write(&p, vec![7u8; size]).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(t(at))
                .unwrap();
        }
        std::fs::write(outside.join("kept.bin"), vec![9u8; 300]).unwrap();
        std::fs::hard_link(outside.join("kept.bin"), root_dir.join("link")).unwrap();
        std::fs::File::options()
            .write(true)
            .open(root_dir.join("link"))
            .unwrap()
            .set_modified(t(3))
            .unwrap();
        // 1500 bytes over a cap of 1000: down to 900; "used" is the oldest but in use.
        let used: HashSet<String> = ["used".to_owned()].into();
        let (n, bytes, total) = evict_dir(&root_dir, 1000, &used, false).unwrap();
        assert_eq!((n, bytes, total), (2, 600, 1500));
        let left: Vec<String> = {
            let mut v: Vec<String> = std::fs::read_dir(&root_dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        assert_eq!(left, ["link", "new", "used"]);
        // The hard link's name in the root goes; the file outside keeps its bytes.
        let (n2, _, _) = evict_dir(&root_dir, 700, &used, false).unwrap();
        assert_eq!(n2, 1);
        assert!(!root_dir.join("link").exists());
        assert_eq!(
            std::fs::read(outside.join("kept.bin")).unwrap(),
            vec![9u8; 300]
        );
    }
}
