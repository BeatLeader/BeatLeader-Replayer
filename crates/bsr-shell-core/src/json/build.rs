use super::{Json, Object};

/// The entries in their order.
pub fn object<const N: usize>(entries: [(&str, Json); N]) -> Object {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

pub fn texts<S: AsRef<str>>(items: &[S]) -> Json {
    Json::Arr(items.iter().map(|item| Json::str(item.as_ref())).collect())
}

/// null for none.
pub fn optional_text(text: Option<&str>) -> Json {
    text.map_or(Json::Null, Json::str)
}

impl Json {
    /// An object of the entries in their order.
    pub fn object<const N: usize>(entries: [(&str, Json); N]) -> Json {
        Json::Obj(object(entries))
    }
}
