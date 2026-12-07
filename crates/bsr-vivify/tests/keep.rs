//! The kept Vivify content's rules against the page's former site/src/app/vivify-keep.ts (tests/fixtures/
//! js-vivifykeep.json, frozen): the game version's text gate, a pack's text, whether content serves another replay.

use bsr_vivify::pack::{has_text, text_drawn, Content};
use serde_json::Value;

fn fixture() -> Value {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-vivifykeep.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn kept_content_as_the_page() {
    let fx = fixture();
    for c in fx["textDrawn"].as_array().unwrap() {
        assert_eq!(
            text_drawn(c["version"].as_str()),
            c["drawn"].as_bool().unwrap(),
            "{c}"
        );
    }
    for c in fx["packHasText"].as_array().unwrap() {
        let pack: Vec<u8> = c["pack"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_u64().unwrap() as u8)
            .collect();
        assert_eq!(has_text(&pack), c["hasText"].as_bool().unwrap(), "{c}");
    }
    for c in fx["contentFits"].as_array().unwrap() {
        let content = c["content"].as_object().map(|o| Content {
            text_drawn: o["textDrawn"].as_bool().unwrap(),
            has_text: o["hasText"].as_bool().unwrap(),
        });
        let fits = content.is_some_and(|content| content.fits(c["version"].as_str()));
        assert_eq!(fits, c["fits"].as_bool().unwrap(), "{c}");
    }
}
