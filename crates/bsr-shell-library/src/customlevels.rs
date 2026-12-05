use bsr_shell_core::json::{obj_get, obj_remove, obj_set, Json, Object};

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

fn text_value<'a>(object: &'a [(String, Json)], key: &str) -> Option<&'a str> {
    obj_get(object, key).and_then(Json::as_str)
}

/// Two JS objects: integer-like keys first, ascending, then the others in insertion order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HashCache {
    folder_hashes: Object,
    hash_folders: Object,
    pub dirty: bool,
}

impl HashCache {
    pub fn from_json(json: Option<&Json>) -> HashCache {
        let texts = |key: &str| -> Object {
            let mut texts = Object::new();
            if let Some(Json::Obj(object)) = json.and_then(|json| json.get(key)) {
                for (k, value) in object.iter().filter(|(_, value)| value.as_str().is_some()) {
                    obj_set(&mut texts, k, value.clone());
                }
            }
            texts
        };
        HashCache {
            folder_hashes: texts("folderHashes"),
            hash_folders: texts("hashFolders"),
            dirty: false,
        }
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(vec![
            ("folderHashes".into(), Json::Obj(self.folder_hashes.clone())),
            ("hashFolders".into(), Json::Obj(self.hash_folders.clone())),
        ])
    }

    pub fn prune(&mut self, present: &dyn Fn(&str) -> bool) {
        let gone: Vec<(String, String)> = self
            .folder_hashes
            .iter()
            .filter(|(name, _)| !present(name))
            .map(|(name, hash)| (name.clone(), hash.as_str().unwrap_or("").to_owned()))
            .collect();
        for (name, hash) in gone {
            obj_remove(&mut self.folder_hashes, &name);
            if text_value(&self.hash_folders, &hash) == Some(name.as_str()) {
                obj_remove(&mut self.hash_folders, &hash);
            }
            self.dirty = true;
        }
    }

    pub fn folder_hash(&self, name_lower: &str) -> Option<&str> {
        text_value(&self.folder_hashes, name_lower)
    }

    pub fn folder_of(&self, hash: &str) -> Option<&str> {
        text_value(&self.hash_folders, hash)
    }

    pub fn set(&mut self, name_lower: &str, hash: &str) {
        if let Some(previous) = self.folder_hash(name_lower).map(str::to_owned) {
            if self.folder_of(&previous) == Some(name_lower) {
                obj_remove(&mut self.hash_folders, &previous);
            }
        }
        obj_set(&mut self.folder_hashes, name_lower, Json::str(hash));
        obj_set(&mut self.hash_folders, hash, Json::str(name_lower));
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
            vec![("a".to_owned(), Json::str("h3"))]
        );
        assert_eq!(pruned.folder_of("h2"), None);
        assert!(pruned.dirty);
    }

    #[test]
    fn cache_keys_in_javascript_object_order() {
        let mut cache = HashCache::default();
        for (name, hash) in [
            ("b song", "1111"),
            ("10", "aaaa"),
            ("2", "0042"),
            ("a", "7"),
            ("4294967295", "4294967294"),
        ] {
            cache.set(name, hash);
        }
        assert_eq!(
            cache.to_json().stringify(),
            r#"{"folderHashes":{"2":"0042","10":"aaaa","b song":"1111","a":"7","4294967295":"4294967294"},"hashFolders":{"7":"a","1111":"b song","4294967294":"4294967295","aaaa":"10","0042":"2"}}"#
        );
    }
}
