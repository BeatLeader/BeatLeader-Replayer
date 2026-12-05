//! The chat model and its message parts against web/live-chat.js (tests/fixtures/js-live.json).

mod common;

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::{
    link_parts, mentions_you, message_parts, replies_to_you, text_parts, ChatMessage, ChatModel,
    EmoteIndex, LinkPart, Part, Reader, You,
};
use common::*;

fn part_json(p: &Part) -> Json {
    match p {
        Part::Text(t) => Json::Arr(vec![Json::str("text"), Json::str(t)]),
        Part::Mention { user_id, name, me } => Json::Arr(vec![
            Json::str("mention"),
            user_id.as_deref().map_or(Json::Null, Json::str),
            Json::str(name),
            Json::Bool(*me),
        ]),
        Part::Emote(e) => Json::Arr(vec![
            Json::str("emote"),
            Json::str(&e.code),
            Json::str(&e.url),
        ]),
    }
}

fn emote_index(fx: &Json) -> EmoteIndex {
    // the fixture's channel info: the emotes of its model case
    let models = arr(get(get(fx, "chat"), "models"));
    let info = arr(get(&models[0], "steps"))
        .iter()
        .find(|s| s.get("op").and_then(Json::as_str) == Some("setInfo") && get(s, "info").truthy())
        .map(|s| get(s, "info").clone())
        .unwrap();
    let mut model = ChatModel::default();
    model.set_info(&info);
    model.emotes
}

#[test]
fn message_parts_as_the_page() {
    let fx = fixture();
    let chat = get(&fx, "chat");
    let emotes = emote_index(&fx);
    for c in arr(get(chat, "parts")) {
        let m = ChatMessage::of(get(c, "message"));
        let o = get(c, "options");
        let reader = Reader {
            you_id: o.get("youId").and_then(Json::as_str),
            you_name: o.get("youName").and_then(Json::as_str),
            emotes: Some(&emotes),
        };
        let got = Json::Arr(message_parts(&m, reader).iter().map(part_json).collect());
        same(&got, get(c, "parts"), &get(c, "message").stringify());
    }
    for c in arr(get(chat, "links")) {
        let c = arr(c);
        let got = Json::Arr(
            link_parts(text(&c[0]))
                .into_iter()
                .map(|p| match p {
                    LinkPart::Text(t) => Json::Arr(vec![Json::str("text"), Json::Str(t)]),
                    LinkPart::Link(l) => Json::Arr(vec![Json::str("link"), Json::Str(l)]),
                })
                .collect(),
        );
        same(&got, &c[1], text(&c[0]));
    }
    for c in arr(get(chat, "textParts")) {
        let c = arr(c);
        let got = Json::Arr(
            text_parts(text(&c[0]), Some("me"))
                .iter()
                .map(part_json)
                .collect(),
        );
        same(&got, &c[1], text(&c[0]));
    }
    for c in arr(get(chat, "highlights")) {
        let c = arr(c);
        let m = ChatMessage::of(&c[0]);
        let you = c[1].truthy().then(|| You {
            id: c[1].get("id").and_then(Json::as_str).map(str::to_owned),
            name: c[1].get("name").and_then(Json::as_str).map(str::to_owned),
            ..You::default()
        });
        assert_eq!(
            (
                Json::Bool(mentions_you(&m, you.as_ref())),
                Json::Bool(replies_to_you(&m, you.as_ref()))
            ),
            (c[2].clone(), c[3].clone()),
            "{}",
            c[0].stringify()
        );
    }
}

fn model_snap(m: &ChatModel) -> Json {
    let poll = m.poll.as_ref().map_or(Json::Null, |p| {
        obj(vec![
            ("id", p.get("id").cloned().unwrap_or(Json::Null)),
            ("myVote", p.get("myVote").cloned().unwrap_or(Json::Null)),
        ])
    });
    obj(vec![
        (
            "ids",
            Json::Arr(m.messages.iter().map(|x| x.id.clone()).collect()),
        ),
        ("lastSeq", Json::Num(m.last_seq)),
        ("hasMore", Json::Bool(m.has_more)),
        (
            "pinned",
            m.pinned.as_ref().map_or(Json::Null, |p| p.id.clone()),
        ),
        ("poll", poll),
        ("settings", m.settings.clone()),
        (
            "you",
            m.you.as_ref().map_or(Json::Null, |y| {
                y.id.as_deref().map_or(Json::Null, Json::str)
            }),
        ),
        (
            "features",
            Json::Arr(m.features.iter().map(|f| Json::str(f)).collect()),
        ),
        ("infoVersion", opt_num(m.info_version)),
        ("version", Json::Num(m.version as f64)),
    ])
}

#[test]
fn the_chat_model_as_the_page() {
    let fx = fixture();
    for c in arr(get(get(&fx, "chat"), "models")) {
        let name = text(get(c, "name"));
        let mut m = ChatModel::default();
        for (k, (step, want)) in arr(get(c, "steps"))
            .iter()
            .zip(arr(get(c, "trace")))
            .enumerate()
        {
            let field = |key: &str| step.get(key).filter(|v| v.truthy());
            let out = match text(get(step, "op")) {
                "state" => Json::Bool(m.state(
                    get(step, "msg"),
                    step.get("fresh").is_some_and(Json::truthy),
                )),
                "history" => {
                    m.history(get(step, "msg"));
                    Json::Null
                }
                "add" => Json::Bool(m.add(get(step, "message"))),
                "deleted" => Json::Num(m.deleted(get(step, "id")) as f64),
                "userCleared" => Json::Num(m.user_cleared(get(step, "id")) as f64),
                "cleared" => Json::Num(m.cleared() as f64),
                "setPinned" => {
                    m.set_pinned(field("message"));
                    Json::Null
                }
                "setSettings" => {
                    m.set_settings(field("settings"));
                    Json::Null
                }
                "setYou" => {
                    m.set_you(field("you"));
                    Json::Null
                }
                "setPoll" => {
                    m.set_poll(field("poll"));
                    Json::Null
                }
                "voted" => {
                    m.voted(get(step, "pollId"), get(step, "option"));
                    Json::Null
                }
                "setInfo" => {
                    m.set_info(get(step, "info"));
                    Json::Null
                }
                "historyRequest" => obj(m
                    .history_request()
                    .fields()
                    .into_iter()
                    .map(|(k, v)| (if k == "afterSeq" { "afterSeq" } else { "limit" }, v))
                    .collect()),
                "visible" => {
                    let args = get(step, "args");
                    let back = (get(args, "live") == &Json::Bool(false))
                        .then(|| (get(args, "recordingId"), num(get(args, "t"))));
                    let v = m.visible(back);
                    obj(vec![
                        (
                            "ids",
                            Json::Arr(v.list.iter().map(|x| x.id.clone()).collect()),
                        ),
                        ("later", Json::Num(v.later as f64)),
                    ])
                }
                "marks" => Json::Arr(
                    m.marks(get(step, "recordingId"))
                        .into_iter()
                        .map(Json::Num)
                        .collect(),
                ),
                "has" => Json::Bool(m.has(text(get(step, "feature")))),
                op => panic!("no op {op}"),
            };
            let got = Json::Arr(vec![out, model_snap(&m)]);
            same(
                &got,
                want,
                &format!("{name}: step {k} {}", step.stringify()),
            );
        }
    }
}
