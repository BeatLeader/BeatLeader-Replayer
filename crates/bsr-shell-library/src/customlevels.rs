//! web/customlevels.js: a map asked for by its hash is looked for in the viewer's CustomLevels folder before it is
//! downloaded: folders whose name holds the hash first, then the others by their SongCore hash, cached per folder name.

use bsr_shell_core::json::Json;

const CUSTOM_LEVEL_PREFIX: &str = "custom_level_";

/// Lower case without "custom_level_", the first 40 characters; empty when shorter.
pub fn normalize_replay_hash(hash: &str) -> String {
    let n = hash.to_lowercase().replacen(CUSTOM_LEVEL_PREFIX, "", 1);
    if n.chars().count() >= 40 {
        n.chars().take(40).collect()
    } else {
        String::new()
    }
}

pub fn named(name_lower: &str, target: &str) -> bool {
    name_lower.contains(target) || name_lower.contains(&format!("{CUSTOM_LEVEL_PREFIX}{target}"))
}

/// Indices into `names`: the named folders first, each group in the listing's order.
pub fn search_order(names: &[String], target: &str) -> Vec<usize> {
    let lower: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let (mut a, b): (Vec<usize>, Vec<usize>) = (0..names.len()).partition(|&i| named(&lower[i], target));
    a.extend(b);
    a
}

/// One root folder's persistent folder name <-> hash cache: lower-case names, insertion order kept (JS object keys).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HashCache {
    pub folder_hashes: Vec<(String, String)>,
    pub hash_folders: Vec<(String, String)>,
    pub dirty: bool,
}

fn get<'a>(v: &'a [(String, String)], k: &str) -> Option<&'a str> {
    v.iter().find(|(a, _)| a == k).map(|(_, b)| b.as_str())
}

fn put(v: &mut Vec<(String, String)>, k: &str, val: &str) {
    match v.iter_mut().find(|(a, _)| a == k) {
        Some(e) => e.1 = val.to_owned(),
        None => v.push((k.to_owned(), val.to_owned())),
    }
}

impl HashCache {
    /// {folderHashes, hashFolders}; anything else: empty.
    pub fn from_json(j: Option<&Json>) -> HashCache {
        let pairs = |k: &str| -> Vec<(String, String)> {
            match j.and_then(|j| j.get(k)) {
                Some(Json::Obj(o)) => o.iter().filter_map(|(a, b)| b.as_str().map(|b| (a.clone(), b.to_owned()))).collect(),
                _ => Vec::new(),
            }
        };
        HashCache { folder_hashes: pairs("folderHashes"), hash_folders: pairs("hashFolders"), dirty: false }
    }

    pub fn to_json(&self) -> Json {
        let obj = |v: &[(String, String)]| Json::Obj(v.iter().map(|(a, b)| (a.clone(), Json::str(b))).collect());
        Json::Obj(vec![("folderHashes".into(), obj(&self.folder_hashes)), ("hashFolders".into(), obj(&self.hash_folders))])
    }

    /// Forgets the folders not in the listing (`present` takes lower-case names).
    pub fn prune(&mut self, present: &dyn Fn(&str) -> bool) {
        let gone: Vec<(String, String)> = self.folder_hashes.iter().filter(|(n, _)| !present(n)).cloned().collect();
        for (name, h) in gone {
            self.folder_hashes.retain(|(n, _)| *n != name);
            if get(&self.hash_folders, &h) == Some(name.as_str()) {
                self.hash_folders.retain(|(k, _)| *k != h);
            }
            self.dirty = true;
        }
    }

    pub fn folder_hash(&self, name_lower: &str) -> Option<&str> {
        get(&self.folder_hashes, name_lower)
    }

    pub fn folder_of(&self, hash: &str) -> Option<&str> {
        get(&self.hash_folders, hash)
    }

    pub fn set(&mut self, name_lower: &str, hash: &str) {
        if let Some(prev) = get(&self.folder_hashes, name_lower).map(str::to_owned) {
            if get(&self.hash_folders, &prev) == Some(name_lower) {
                self.hash_folders.retain(|(k, _)| *k != prev);
            }
        }
        put(&mut self.folder_hashes, name_lower, hash);
        put(&mut self.hash_folders, hash, name_lower);
        self.dirty = true;
    }
}

/// What the search does with one folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Found,
    /// Its cached hash is another map's.
    Skip,
    /// Compute its SongCore hash.
    Hash,
}

pub fn step(cache: &HashCache, name_lower: &str, target: &str) -> Step {
    let cached = cache.folder_hash(name_lower);
    if named(name_lower, target) || cached == Some(target) {
        Step::Found
    } else if cached.is_some() {
        Step::Skip
    } else {
        Step::Hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn hashes_and_order() {
        assert_eq!(normalize_replay_hash(&format!("custom_level_{}", H.to_uppercase())), H);
        assert_eq!(normalize_replay_hash(&format!("{H}ff")), H);
        assert_eq!(normalize_replay_hash("abc"), "");
        let names: Vec<String> = ["1a2b (Song - Mapper)", &format!("{} (x)", H.to_uppercase()), "other", &format!("custom_level_{H}")].iter().map(|s| s.to_string()).collect();
        assert_eq!(search_order(&names, H), vec![1, 3, 0, 2]);
    }

    #[test]
    fn cache() {
        let mut c = HashCache::default();
        c.set("a", "h1");
        c.set("b", "h2");
        assert_eq!(c.folder_of("h1"), Some("a"));
        // A changed hash drops the old reverse entry.
        c.set("a", "h3");
        assert_eq!((c.folder_of("h1"), c.folder_of("h3")), (None, Some("a")));
        assert_eq!(step(&c, "a", "h3"), Step::Found);
        assert_eq!(step(&c, "a", "h2"), Step::Skip);
        assert_eq!(step(&c, "new", "h2"), Step::Hash);
        let back = HashCache::from_json(Some(&c.to_json()));
        assert_eq!((back.folder_hashes.clone(), back.hash_folders.clone()), (c.folder_hashes.clone(), c.hash_folders.clone()));
        let mut p = back;
        p.prune(&|n| n == "a");
        assert_eq!(p.folder_hashes, vec![("a".to_owned(), "h3".to_owned())]);
        assert_eq!(p.folder_of("h2"), None);
        assert!(p.dirty);
    }
}
