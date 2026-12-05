use crate::number::js_trim;

/// URLSearchParams.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Params(pub Vec<(String, String)>);

impl Params {
    pub fn parse(text: &str) -> Params {
        let text = text.strip_prefix('?').unwrap_or(text);
        Params(
            url::form_urlencoded::parse(text.as_bytes())
                .into_owned()
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, key: &str, value: &str) {
        match self.0.iter().position(|(k, _)| k == key) {
            Some(first) => {
                self.0[first].1 = value.to_owned();
                let later = self.0.split_off(first + 1);
                self.0.extend(later.into_iter().filter(|(k, _)| k != key));
            }
            None => self.0.push((key.to_owned(), value.to_owned())),
        }
    }

    pub fn delete(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }

    pub fn to_query(&self) -> String {
        let mut serializer = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in &self.0 {
            serializer.append_pair(key, value);
        }
        serializer.finish()
    }

    pub(super) fn trimmed(&self, key: &str) -> Option<String> {
        self.get(key)
            .map(js_trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    }
}
