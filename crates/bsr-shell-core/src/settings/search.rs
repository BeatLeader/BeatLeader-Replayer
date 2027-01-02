/// Every query word starts a word of the text, case aside; spaces and punctuation skipped ("hitsound" finds "Hit
/// sounds"), camelCase keys split ("fov" finds "freeCameraFov").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsSearch {
    words: Vec<String>,
}

impl SettingsSearch {
    pub fn new(query: &str) -> Option<SettingsSearch> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|word| {
                word.chars()
                    .filter(|c| c.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect::<String>()
            })
            .filter(|word| !word.is_empty())
            .collect();
        (!words.is_empty()).then_some(SettingsSearch { words })
    }

    pub fn matches(&self, text: &str) -> bool {
        let mut letters = String::with_capacity(text.len());
        let mut starts = Vec::new();
        let mut before: Option<char> = None;
        for c in text.chars() {
            if c.is_alphanumeric() {
                let starts_word = before.is_none_or(|b| {
                    !b.is_alphanumeric()
                        || (b.is_lowercase() && c.is_uppercase())
                        || (b.is_numeric() != c.is_numeric())
                });
                if starts_word {
                    starts.push(letters.len());
                }
                letters.extend(c.to_lowercase());
            }
            before = Some(c);
        }
        self.words.iter().all(|word| {
            starts
                .iter()
                .any(|&at| letters[at..].starts_with(word.as_str()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::SettingsSearch;

    fn finds(query: &str, text: &str) -> bool {
        SettingsSearch::new(query).is_some_and(|search| search.matches(text))
    }

    #[test]
    fn a_blank_query_is_no_search() {
        assert_eq!(SettingsSearch::new("  \t "), None);
        assert_eq!(SettingsSearch::new("- ."), None);
    }

    #[test]
    fn words_match_at_word_starts() {
        assert!(finds("trail", "Trail length"));
        assert!(finds("len", "Trail length"));
        assert!(!finds("ength", "Trail length"));
        assert!(finds("TRAIL LEN", "trail length"));
        assert!(!finds("trail width", "Trail length"));
    }

    #[test]
    fn words_may_run_across_spaces_and_fields() {
        assert!(finds("hitsound", "Hit sounds"));
        assert!(finds("framerate", "Frame rate limit"));
        assert!(finds("back zoom", "Camera\nBack camera\nZoom"));
    }

    #[test]
    fn keys_split_at_camel_case_and_digits() {
        assert!(finds("fov", "freeCameraFov"));
        assert!(finds("limit", "fpsLimit"));
        assert!(finds("boost", "environment0BoostColor"));
        assert!(finds("0", "environment0BoostColor"));
        assert!(!finds("amera", "freeCameraFov"));
    }

    #[test]
    fn punctuation_and_case_are_skipped() {
        assert!(finds("autocut", "Auto-cut"));
        assert!(finds("auto-cut", "Auto cut"));
        assert!(finds("ÉCRAN", "écran courbé"));
        assert!(finds("1.5", "1.5 s"));
    }
}
