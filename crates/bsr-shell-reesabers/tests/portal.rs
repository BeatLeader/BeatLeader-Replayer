//! The portal browser's query and page, the replay player's setup and the profile GET's statuses against what the
//! page's reesabers.svelte.ts and PresetBrowser.svelte made of them (tests/fixtures/js-portal.json, frozen in
//! tools/shell-fixtures.mjs).

use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;

const API: &str = "https://api.beatleader.com";

fn fixture() -> Json {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/js-portal.json");
    json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn list<'a>(v: &'a Json, key: &str) -> &'a [Json] {
    v.get(key)
        .and_then(Json::as_array)
        .unwrap_or_else(|| panic!("fixture: no {key}"))
}

fn text<'a>(v: &'a Json, key: &str) -> &'a str {
    v.get(key).and_then(Json::as_str).unwrap()
}

fn number(v: &Json, key: &str) -> f64 {
    v.get(key).and_then(Json::as_f64).unwrap()
}

fn status(v: &Json) -> Option<u16> {
    v.get("status").and_then(Json::as_f64).map(|s| s as u16)
}

#[test]
fn browse_queries() {
    let fx = fixture();
    assert_eq!(number(&fx, "pageSize"), f64::from(PAGE_SIZE));
    for case in list(&fx, "queries") {
        let scope = Scope::ALL
            .into_iter()
            .find(|s| s.tab() == text(case, "tab"))
            .unwrap();
        let b = case.get("browse").unwrap();
        let query = BrowseQuery {
            search: text(b, "search").to_owned(),
            sort: text(b, "sort").parse().unwrap(),
            desc: text(b, "order") == "desc",
            parts: number(b, "parts") as u32,
            tags: number(b, "tags") as u32,
            page: number(b, "page") as u32,
        };
        assert_eq!(query.url(API, scope), text(case, "url"), "{case:?}");
    }
    let first = BrowseQuery::new(Scope::Notes);
    assert_eq!(
        (first.parts, first.page, first.desc),
        (Scope::Notes.parts(), 1, true)
    );
    assert_eq!(
        Sort::ALL.map(Sort::id),
        [
            "new",
            "trending",
            "updated",
            "top",
            "downloads",
            "comments",
            "name"
        ]
    );
}

#[test]
fn browse_pages() {
    let fx = fixture();
    for case in list(&fx, "browse") {
        let page = BrowsePage::read(text(case, "text")).unwrap();
        assert_eq!(text(case, "error"), "");
        assert_eq!(
            f64::from(page_count(page.total)),
            number(case, "pages"),
            "{case:?}"
        );
        let cards = list(case, "cards");
        assert_eq!(page.cards.len(), cards.len(), "{case:?}");
        for (got, want) in page.cards.iter().zip(cards) {
            assert_eq!(got.name, text(want, "name"), "{want:?}");
            assert_eq!(got.owner, text(want, "owner"), "{want:?}");
            assert_eq!(f64::from(got.parts), number(want, "parts"), "{want:?}");
            assert_eq!(
                got.cover.as_deref(),
                want.get("cover").and_then(Json::as_str)
            );
            assert_eq!(
                got.record.as_ref().unwrap_or(&Json::Null),
                want.get("record").unwrap(),
                "{want:?}"
            );
            assert_eq!(got.id, id_of(want.get("id")), "{want:?}");
        }
    }
}

/// The page showed the browser's own message (a SyntaxError, a TypeError on null): the shared text instead.
#[test]
fn browse_answers_that_do_not_read() {
    for text in ["not json", "null", "", "{"] {
        assert_eq!(
            BrowsePage::read(text),
            Err("Presets could not load: the portal's answer does not read".to_owned())
        );
    }
    assert_eq!(page_count(0), 1);
    assert_eq!(page_count(24), 1);
    assert_eq!(page_count(25), 2);
}

#[test]
fn player_setups() {
    let fx = fixture();
    for case in list(&fx, "players") {
        let got = player_answer(status(case), text(case, "text"));
        let want = case.get("answer").unwrap();
        let Some(body) = got else {
            assert_eq!(want, &Json::Null, "{case:?}");
            continue;
        };
        assert_eq!(
            body.setup.to_json(),
            *want.get("setup").unwrap(),
            "{case:?}"
        );
        assert_eq!(
            Json::Bool(body.shown),
            *want.get("shown").unwrap(),
            "{case:?}"
        );
        // the page kept each record with its card's cover (none here)
        let records: Vec<Json> = body
            .presets
            .iter()
            .filter_map(normalize_record)
            .map(|record| {
                let Json::Obj(mut fields) = record else {
                    unreachable!()
                };
                fields.push(("cover".to_owned(), Json::Null));
                Json::Obj(fields)
            })
            .collect();
        assert_eq!(records, list(case, "records"), "{case:?}");
    }
}

#[test]
fn profile_statuses() {
    let fx = fixture();
    for case in list(&fx, "profiles") {
        let [status, want] = case.as_array().unwrap() else {
            panic!("{case:?}")
        };
        let status = status.as_f64().map(|s| s as u16);
        let want = match want.as_str().unwrap() {
            "body" => AnswerStatus::Body,
            "loggedOut" => AnswerStatus::LoggedOut,
            "empty" => AnswerStatus::Empty,
            _ => AnswerStatus::Unread,
        };
        assert_eq!(answer_status(status), want, "{case:?}");
    }
}
