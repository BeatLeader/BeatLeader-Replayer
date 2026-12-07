use super::normalize_difficulty;

/// A map view as the song time's carry-over compares them: the source's BeatSaver key and hash, the map's hash, the
/// difficulty and the characteristic. An empty text counts as none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapViewKey {
    pub key: Option<String>,
    pub source_hash: Option<String>,
    pub hash: Option<String>,
    pub difficulty: Option<String>,
    pub mode: Option<String>,
}

fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

impl MapViewKey {
    fn id(&self) -> Option<String> {
        text(&self.hash)
            .or(text(&self.source_hash))
            .map(str::to_owned)
            .or_else(|| text(&self.key).map(|key| format!("key:{key}")))
    }

    fn mode(&self) -> &str {
        text(&self.mode).unwrap_or("Standard")
    }
}

/// The same map and difficulty: the song time carries over between them.
pub fn same_map_view(a: &MapViewKey, b: &MapViewKey) -> bool {
    let same_id = a.id().is_some_and(|id| Some(id) == b.id());
    let same_key = text(&a.key).is_some_and(|key| Some(key) == text(&b.key));
    let same_hash = text(&a.hash).is_some_and(|hash| Some(hash) == text(&b.hash));
    let difficulty = |m: &MapViewKey| m.difficulty.as_deref().and_then(normalize_difficulty);
    (same_id || same_key || same_hash) && difficulty(a) == difficulty(b) && a.mode() == b.mode()
}
