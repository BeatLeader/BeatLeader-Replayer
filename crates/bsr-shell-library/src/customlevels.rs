use bsr_shell_core::json::Json;

const CUSTOM_LEVEL_PREFIX: &str = "custom_level_";
const HASH_LENGTH: usize = 40;

pub fn normalize_replay_hash(hash: &str) -> String {
    let normalized = hash.to_lowercase().replacen(CUSTOM_LEVEL_PREFIX, "", 1);
    if normalized.chars().count() >= HASH_LENGTH {
        normalized.chars().take(HASH_LENGTH).collect()
    } else {
        String::new()
    }
}

fn named(name_lower: &str, target: &str) -> bool {
    name_lower.contains(target) || name_lower.contains(&format!("{CUSTOM_LEVEL_PREFIX}{target}"))
}

pub fn search_order(names: &[String], target: &str) -> Vec<usize> {
    let (mut order, others): (Vec<usize>, Vec<usize>) =
        (0..names.len()).partition(|&i| named(&names[i].to_lowercase(), target));
    order.extend(others);
    order
}

/// Insertion-ordered, as a JS object's keys.
type Pairs = Vec<(String, String)>;

fn pair_value<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value.as_str())
}

fn set_pair(pairs: &mut Pairs, key: &str, value: &str) {
    match pairs.iter_mut().find(|(k, _)| k == key) {
        Some(pair) => pair.1 = value.to_owned(),
        None => pairs.push((key.to_owned(), value.to_owned())),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HashCache {
    folder_hashes: Pairs,
    hash_folders: Pairs,
    pub dirty: bool,
}

impl HashCache {
    pub fn from_json(json: Option<&Json>) -> HashCache {
        let pairs = |key: &str| -> Pairs {
            match json.and_then(|json| json.get(key)) {
                Some(Json::Obj(object)) => object
                    .iter()
                    .filter_map(|(k, value)| {
                        value.as_str().map(|value| (k.clone(), value.to_owned()))
                    })
                    .collect(),
                _ => Vec::new(),
            }
        };
        HashCache {
            folder_hashes: pairs("folderHashes"),
            hash_folders: pairs("hashFolders"),
            dirty: false,
        }
    }

    pub fn to_json(&self) -> Json {
        let object = |pairs: &[(String, String)]| {
            Json::Obj(
                pairs
                    .iter()
                    .map(|(key, value)| (key.clone(), Json::str(value)))
                    .collect(),
            )
        };
        Json::Obj(vec![
            ("folderHashes".into(), object(&self.folder_hashes)),
            ("hashFolders".into(), object(&self.hash_folders)),
        ])
    }

    pub fn prune(&mut self, present: &dyn Fn(&str) -> bool) {
        let gone: Pairs = self
            .folder_hashes
            .iter()
            .filter(|(name, _)| !present(name))
            .cloned()
            .collect();
        for (name, hash) in gone {
            self.folder_hashes.retain(|(folder, _)| *folder != name);
            if pair_value(&self.hash_folders, &hash) == Some(name.as_str()) {
                self.hash_folders.retain(|(key, _)| *key != hash);
            }
            self.dirty = true;
        }
    }

    pub fn folder_hash(&self, name_lower: &str) -> Option<&str> {
        pair_value(&self.folder_hashes, name_lower)
    }

    pub fn folder_of(&self, hash: &str) -> Option<&str> {
        pair_value(&self.hash_folders, hash)
    }

    pub fn set(&mut self, name_lower: &str, hash: &str) {
        if let Some(previous) = self.folder_hash(name_lower).map(str::to_owned) {
            if self.folder_of(&previous) == Some(name_lower) {
                self.hash_folders.retain(|(key, _)| *key != previous);
            }
        }
        set_pair(&mut self.folder_hashes, name_lower, hash);
        set_pair(&mut self.hash_folders, hash, name_lower);
        self.dirty = true;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Found,
    Skip,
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

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn hashes_and_order() {
        assert_eq!(
            normalize_replay_hash(&format!("custom_level_{}", HASH.to_uppercase())),
            HASH
        );
        assert_eq!(normalize_replay_hash(&format!("{HASH}ff")), HASH);
        assert_eq!(normalize_replay_hash("abc"), "");
        let names: Vec<String> = [
            "1a2b (Song - Mapper)",
            &format!("{} (x)", HASH.to_uppercase()),
            "other",
            &format!("custom_level_{HASH}"),
        ]
        .iter()
        .map(|name| name.to_string())
        .collect();
        assert_eq!(search_order(&names, HASH), vec![1, 3, 0, 2]);
    }

    #[test]
    fn cache() {
        let mut cache = HashCache::default();
        cache.set("a", "h1");
        cache.set("b", "h2");
        assert_eq!(cache.folder_of("h1"), Some("a"));
        cache.set("a", "h3");
        assert_eq!(
            (cache.folder_of("h1"), cache.folder_of("h3")),
            (None, Some("a"))
        );
        assert_eq!(step(&cache, "a", "h3"), Step::Found);
        assert_eq!(step(&cache, "a", "h2"), Step::Skip);
        assert_eq!(step(&cache, "new", "h2"), Step::Hash);
        let back = HashCache::from_json(Some(&cache.to_json()));
        assert_eq!(
            (back.folder_hashes.clone(), back.hash_folders.clone()),
            (cache.folder_hashes.clone(), cache.hash_folders.clone())
        );
        let mut pruned = back;
        pruned.prune(&|name| name == "a");
        assert_eq!(
            pruned.folder_hashes,
            vec![("a".to_owned(), "h3".to_owned())]
        );
        assert_eq!(pruned.folder_of("h2"), None);
        assert!(pruned.dirty);
    }
}
