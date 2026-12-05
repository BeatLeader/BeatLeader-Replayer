//! Posting and the v2.1 tools against web/live-chat.js, the panel's pure methods and web/live-chat-tools.js
//! (tests/fixtures/js-live.json).

mod common;

use bsr_shell_core::json::Json;
use bsr_shell_live::chat::compose::{
    command_matches, compose_context, count_text, insert_at, send_fields, ComposeKind, Picked,
};
use bsr_shell_live::chat::texts::{
    cant_chat_text, difficulty_label, error_text, length_text, log_text, queue_rules, quiz_phase,
    request_key, ChatError,
};
use bsr_shell_live::chat::tools::{
    command_fields, emote_upload_url, upload_error_text, CommandForm,
};
use bsr_shell_live::chat::{ChatModel, ChatUser, You};
use common::*;

fn tools() -> Json {
    get(&fixture(), "chatTools").clone()
}

fn you_of(v: &Json) -> Option<You> {
    v.truthy().then(|| You::of(v))
}

fn opt_str(v: &Json) -> Option<&str> {
    v.as_str()
}

#[test]
fn the_composer_as_the_page() {
    let fx = tools();
    for c in arr(get(&fx, "compose")) {
        let c = arr(c);
        let got = compose_context(text(&c[0]), num(&c[1]) as usize).map_or(Json::Null, |x| {
            obj(vec![
                (
                    "kind",
                    Json::str(match x.kind {
                        ComposeKind::Command => "command",
                        ComposeKind::Mention => "mention",
                    }),
                ),
                ("query", Json::Str(x.query)),
                ("start", Json::Num(x.start as f64)),
                ("end", Json::Num(x.end as f64)),
            ])
        });
        same(&got, &c[2], &c[0].stringify());
    }
    for c in arr(get(&fx, "inserts")) {
        let c = arr(c);
        let (t, caret) = insert_at(
            text(&c[0]),
            num(&c[1]) as usize,
            num(&c[2]) as usize,
            text(&c[3]),
        );
        let got = obj(vec![
            ("text", Json::Str(t)),
            ("caret", Json::Num(caret as f64)),
        ]);
        same(&got, &c[4], &c[0].stringify());
    }
    for c in arr(get(&fx, "sends")) {
        let c = arr(c);
        let picked: Vec<Picked> = arr(&c[2])
            .iter()
            .map(|p| Picked {
                id: text(get(p, "id")).to_owned(),
                name: text(get(p, "name")).to_owned(),
            })
            .collect();
        let reply = c[1].truthy().then(|| get(&c[1], "id").clone());
        let got = send_fields(text(&c[0]), reply.as_ref(), &picked).map_or(Json::Null, |f| {
            Json::Arr(vec![Json::str("chat"), Json::Obj(f)])
        });
        same(&got, &c[3], &c[0].stringify());
    }
    for c in arr(get(&fx, "counts")) {
        let c = arr(c);
        let n = num(&c[0]) as usize;
        let sample = text(&c[1]);
        let value: String = if sample.is_empty() {
            String::new()
        } else {
            let unit = sample.chars().next().unwrap();
            std::iter::repeat_n(unit, n / unit.len_utf16()).collect()
        };
        same(&Json::Str(count_text(&value)), &c[2], &c[1].stringify());
    }
}

#[test]
fn commands_and_ranks_as_the_page() {
    let fx = tools();
    let commands = arr(get(&fx, "commands"));
    for c in arr(get(&fx, "commandMatches")) {
        let c = arr(c);
        let you = you_of(&c[0]);
        let got = Json::Arr(
            command_matches(commands, you.as_ref(), opt_str(&c[1]))
                .into_iter()
                .map(|m| {
                    Json::Arr(vec![
                        Json::Str(m.command.name),
                        m.alias.map_or(Json::Null, Json::Str),
                    ])
                })
                .collect(),
        );
        same(
            &got,
            &c[2],
            &format!("{} {}", c[0].stringify(), c[1].stringify()),
        );
    }
    let targets = [
        None,
        Some(("viewer", false)),
        Some(("vip", false)),
        Some(("moderator", false)),
        Some(("broadcaster", false)),
        Some(("viewer", true)),
        Some(("", false)),
    ];
    for r in arr(get(&fx, "ranks")) {
        let v = get(r, "you");
        let you = you_of(v);
        let what = v.stringify();
        let rank = you.as_ref().map_or(0, You::rank);
        assert_eq!(f64::from(rank), num(get(r, "youRank")), "{what}");
        let may: Vec<Json> = [
            Some("viewer"),
            Some("vip"),
            Some("moderator"),
            Some("broadcaster"),
            None,
            Some("x"),
        ]
        .iter()
        .map(|m| Json::Bool(you.as_ref().is_some_and(|y| y.may_use(*m))))
        .collect();
        same(&Json::Arr(may), get(r, "mayUse"), &what);
        let flags = |f: fn(&You) -> bool| Json::Bool(you.as_ref().is_some_and(f));
        same(&flags(You::can_moderate), get(r, "canModerate"), &what);
        same(&flags(You::can_set_roles), get(r, "canSetRoles"), &what);
        let outranks: Vec<Json> = targets
            .iter()
            .map(|t| {
                let target = t.map(|(role, admin)| ChatUser {
                    id: "b".into(),
                    name: String::new(),
                    avatar: String::new(),
                    role: role.parse().ok(),
                    admin,
                    badges: Vec::new(),
                });
                Json::Bool(match (&you, &target) {
                    (Some(y), Some(t)) => y.outranks(t),
                    _ => false,
                })
            })
            .collect();
        same(&Json::Arr(outranks), get(r, "outranks"), &what);
    }
}

#[test]
fn the_texts_as_the_page() {
    let fx = tools();
    for c in arr(get(&fx, "errors")) {
        let c = arr(c);
        let e = ChatError::of(&c[0]);
        same(&Json::Str(error_text(&e, "Ann")), &c[1], &c[0].stringify());
        same(
            &Json::Str(error_text(&e, "the streamer")),
            &c[2],
            &c[0].stringify(),
        );
    }
    let now = num(get(&fx, "now"));
    for c in arr(get(&fx, "cantChat")) {
        let c = arr(c);
        let you = you_of(&c[0]);
        let got =
            |name: &str| cant_chat_text(you.as_ref(), name, now).map_or(Json::Null, Json::Str);
        same(&got("Ann"), &c[1], &c[0].stringify());
        same(&got("the streamer"), &c[2], &c[0].stringify());
    }
    for c in arr(get(&fx, "keys")) {
        let c = arr(c);
        let got = request_key(c[0].as_str().unwrap_or("")).map_or(Json::Null, Json::Str);
        same(&got, &c[1], &c[0].stringify());
    }
    for c in arr(get(&fx, "labels")) {
        let c = arr(c);
        same(
            &Json::Str(difficulty_label(c[0].as_str())),
            &c[1],
            &c[0].stringify(),
        );
    }
    for c in arr(get(&fx, "lengths")) {
        let c = arr(c);
        same(&Json::Str(length_text(&c[0])), &c[1], &c[0].stringify());
    }
    for c in arr(get(&fx, "phases")) {
        let c = arr(c);
        let got = Json::str(quiz_phase(c[0].truthy().then_some(&c[0])).as_str());
        same(&got, &c[1], &c[0].stringify());
    }
    let log_now = num(get(&fx, "logNow"));
    for c in arr(get(&fx, "logs")) {
        let c = arr(c);
        same(
            &Json::Str(log_text(&c[0], log_now)),
            &c[1],
            &c[0].stringify(),
        );
    }
    for c in arr(get(&fx, "rules")) {
        let c = arr(c);
        same(&Json::Str(queue_rules(&c[0])), &c[1], &c[0].stringify());
    }
}

#[test]
fn the_tools_as_the_page() {
    let fx = tools();
    for c in arr(get(&fx, "uploadUrls")) {
        let c = arr(c);
        let got =
            emote_upload_url(text(&c[0]), text(&c[1]), text(&c[2])).map_or(Json::Null, Json::Str);
        same(&got, &c[3], &c[0].stringify());
    }
    for c in arr(get(&fx, "uploadErrors")) {
        let c = arr(c);
        let got = Json::Str(upload_error_text(num(&c[0]) as u16, &c[1]));
        same(&got, &c[2], &c[1].stringify());
    }
    for c in arr(get(&fx, "commandForms")) {
        let c = arr(c);
        let f = &c[0];
        let field = |k: &str| f.get(k).map_or_else(String::new, Json::to_js_string);
        let form = CommandForm {
            name: field("name"),
            kind: field("kind"),
            response: field("response"),
            description: field("description"),
            usage: field("usage"),
            min_role: field("minRole"),
            cooldown: field("cooldown"),
            aliases: field("aliases"),
        };
        let got = match command_fields(&form) {
            Ok(fields) => obj(vec![("fields", Json::Obj(fields))]),
            Err(e) => obj(vec![("error", Json::str(e))]),
        };
        same(&got, &c[1], &f.stringify());
    }
}

#[test]
fn the_model_tools_as_the_page() {
    let fx = tools();
    let model = get(&fx, "model");
    let mut m = ChatModel::default();
    for (k, (step, want)) in arr(get(model, "steps"))
        .iter()
        .zip(arr(get(model, "trace")))
        .enumerate()
    {
        let field = |key: &str| step.get(key).filter(|v| v.truthy());
        let out = match text(get(step, "op")) {
            "setInfo" => {
                m.set_info(get(step, "info"));
                Json::Null
            }
            "setQueue" => {
                m.set_queue(field("queue"));
                Json::Null
            }
            "setYou" => {
                m.set_you(field("you"));
                Json::Null
            }
            "myRequests" => Json::Arr(
                m.my_requests()
                    .into_iter()
                    .map(|i| get(i, "id").clone())
                    .collect(),
            ),
            "quizResult" => {
                m.quiz_result(get(step, "result"));
                Json::Null
            }
            "setLeaderboard" => {
                m.set_leaderboard(field("lb"));
                Json::Null
            }
            op => panic!("no op {op}"),
        };
        let snap = obj(vec![
            ("info", m.info.clone().unwrap_or(Json::Null)),
            ("infoVersion", opt_num(m.info_version)),
            ("queue", m.queue.clone().unwrap_or(Json::Null)),
            (
                "quizResults",
                Json::Arr(
                    m.quiz_results
                        .iter()
                        .map(|(id, r)| Json::Arr(vec![id.clone(), r.clone()]))
                        .collect(),
                ),
            ),
            ("leaderboard", m.leaderboard.clone().unwrap_or(Json::Null)),
            ("version", Json::Num(m.version as f64)),
        ]);
        same(
            &Json::Arr(vec![out, snap]),
            want,
            &format!("step {k} {}", step.stringify()),
        );
    }
}
