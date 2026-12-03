//! The bar's map and player cards (web/info.js songCard / playerCard / mapStats) from what the load knows now.

use bsr_shell::json::js_to_fixed;
use egui::Color32;
use serde_json::Value;

use super::App;
use crate::net::{Cache, Reply};
use crate::ui::cards::{
    Badge, BadgeKind, Card, Cards, Link, MapType, Seg, Stat, StatClass, StatLine, StatPart,
};

/// (`type` bit, name, description, border, fill, icon)
const MAP_TYPES: [(u64, &str, &str, Color32, Color32, &str); 7] = [
    (1, "acc", "Slower map suitable for high accuracy plays.", Color32::from_rgb(0x80, 0x00, 0x80), Color32::from_rgba_premultiplied(0x1b, 0x00, 0x1b, 0x36), "seal"),
    (2, "tech", "Tech map with quirky patterns", Color32::from_rgb(0xff, 0x00, 0x00), Color32::from_rgba_premultiplied(0x36, 0x00, 0x00, 0x36), "snek"),
    (4, "midspeed", "Medium speed map with regular patterns", Color32::from_rgb(0x00, 0x80, 0x00), Color32::from_rgba_premultiplied(0x00, 0x1b, 0x00, 0x36), "midspeed"),
    (8, "speed", "High speed map. Please warm up before playing!", Color32::from_rgb(0xff, 0xa5, 0x00), Color32::from_rgba_premultiplied(0x36, 0x23, 0x00, 0x36), "speed"),
    (16, "fitbeat", "Maps that focus on moving the player with walls (mostly crouch walls, but also dodge walls)", Color32::from_rgb(0x80, 0x00, 0x80), Color32::from_rgba_premultiplied(0x1b, 0x00, 0x1b, 0x36), "fitbeat"),
    (32, "linear", "Maps with low amount of repositioning and rotation required.", Color32::from_rgb(0x00, 0x00, 0xff), Color32::from_rgba_premultiplied(0x00, 0x00, 0x36, 0x36), "linear"),
    (64, "bombReset", "Maps that contains bomb avoidances.", Color32::from_rgb(0xff, 0x00, 0x00), Color32::from_rgba_premultiplied(0x36, 0x00, 0x00, 0x36), "bombavoidance"),
];

fn modifier_tip(m: &str) -> String {
    match m {
        "DA" => "Disappearing Arrows".into(),
        "FS" => "\"Faster Song\" - song is 25% faster".into(),
        "SS" => "\"Slower Song\" - song is 25% slower".into(),
        "SF" => "\"Super Fast Song\" - song is 50% faster".into(),
        "GN" => "Ghost Notes".into(),
        "NA" => "No Arrows".into(),
        "NB" => "No Bombs".into(),
        "NF" => "No Fail".into(),
        "NO" => "No Obstacles(Walls)".into(),
        _ => format!("Modifier {m}"),
    }
}

/// The website's Value: grouped thousands (en-US), `digits` decimals; '' for a non-number.
fn value(v: Option<f64>, digits: usize) -> String {
    let Some(v) = v.filter(|v| v.is_finite()) else {
        return String::new();
    };
    let fixed = js_to_fixed(v.abs(), digits);
    let (int, frac) = fixed
        .split_once('.')
        .map_or((fixed.as_str(), None), |(a, b)| (a, Some(b)));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if v < 0.0 && fixed.trim_matches(|c| c == '0' || c == '.') != "" {
        "-"
    } else {
        ""
    };
    format!(
        "{sign}{grouped}{}",
        frac.map_or(String::new(), |f| format!(".{f}"))
    )
}

/// Rounded, groups of three digits split by spaces.
fn thousands(v: f64) -> String {
    let s = format!("{}", v.round() as i64);
    let (sign, digits) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

/// The website's LeaderboardStats.svelte defaultJumpDistance.
fn default_jump_distance(bpm: f64, njs: f64, offset: f64) -> Option<f64> {
    if !(bpm != 0.0 && bpm.is_finite()) || !(njs != 0.0 && njs.is_finite()) {
        return None;
    }
    let mut halfjump = 4.0;
    let num = 60.0 / bpm;
    let njs = if njs <= 0.01 { 10.0 } else { njs };
    while njs * num * halfjump > 18.0 {
        halfjump /= 2.0;
    }
    halfjump += offset;
    if halfjump < 0.25 {
        halfjump = 0.25;
    }
    Some(60.0 / bpm * halfjump * njs * 2.0)
}

/// toLocaleDateString(undefined, {year: 'numeric', month: 'short', day: 'numeric'}) as en-US writes it, in UTC.
fn date_text(unix: i64) -> String {
    let (y, m, d) = crate::applog::civil_from_days(unix.div_euclid(86_400));
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
}

fn text(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_f64().map(|n| bsr_shell::json::js_number(n)))
        .unwrap_or_default()
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn difficulty_badge(d: &str) -> Option<(&'static str, Color32)> {
    Some(match d {
        "Easy" => ("Easy", Color32::from_rgb(0x3c, 0xb3, 0x71)),
        "Normal" => ("Normal", Color32::from_rgb(0x59, 0xb0, 0xf4)),
        "Hard" => ("Hard", Color32::from_rgb(0xff, 0x63, 0x47)),
        "Expert" => ("Expert", Color32::from_rgb(0xbf, 0x2a, 0x42)),
        "ExpertPlus" => ("Expert+", Color32::from_rgb(0x8f, 0x48, 0xdb)),
        _ => return None,
    })
}

#[derive(Default)]
pub(super) struct CardState {
    lb_for: Option<String>,
    lb_req: Option<u64>,
    /// (song BPM, crouch walls, dodge walls)
    lb: Option<(Option<f64>, Option<f64>, Option<f64>)>,
    /// hash -> (key, mapper)
    pub beatsaver: std::collections::HashMap<String, (Option<String>, Option<String>)>,
    pub player: Option<Value>,
}

impl App {
    /// The song's BPM and wall statistics: one GET the first time the map card shows.
    fn card_leaderboard(&mut self, id: &str) {
        if self.card.lb_for.as_deref() == Some(id) {
            return;
        }
        self.card.lb_for = Some(id.to_owned());
        self.card.lb = None;
        let api = bsr_shell::sources::api_url("replayx.beatleader.com");
        let r = self.net.get(
            &format!("{api}/leaderboard/{}?page=1&count=1", id),
            Cache::Mutable,
            false,
        );
        self.card.lb_req = Some(r);
    }

    pub(super) fn card_reply(&mut self, reply: &Reply) -> bool {
        if self.card.lb_req != Some(reply.id) {
            return false;
        }
        self.card.lb_req = None;
        let j = reply
            .result
            .as_ref()
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(b).ok());
        if let Some(j) = j {
            let st = &j["difficulty"]["difficultyStatistics"];
            self.card.lb = Some((
                num(&j["song"]["bpm"]),
                num(&st["crouchWalls"]),
                num(&st["dodgeWalls"]),
            ));
        }
        true
    }

    /// `want_song`: the map card shows, so its leaderboard is fetched.
    pub(super) fn cards(&mut self, want_song: bool) -> Cards {
        let Some(l) = self.load.as_ref() else {
            return Cards::default();
        };
        let score = l.loader.score.clone();
        let replay = l.loader.replay_info.clone();
        let session = l.loader.session.clone();
        let preview = l.loader.is_preview();
        let hash = l
            .loader
            .map_hash
            .clone()
            .filter(|h| h.len() == 40)
            .map(|h| h.to_lowercase());
        let (mode, difficulty) = (l.loader.mode.clone(), l.loader.difficulty.clone());
        // A BeatSaver zip whose URL lacks the replay's hash is another version of the map.
        let replay_hash = replay
            .as_ref()
            .map(|r| {
                text(&r["hash"])
                    .to_lowercase()
                    .replace("custom_level_", "")
                    .chars()
                    .take(40)
                    .collect::<String>()
            })
            .unwrap_or_default();
        let outdated = l.loader.zip_url.as_ref().is_some_and(|z| {
            z.contains("beatsaver")
                && !replay_hash.is_empty()
                && !z.to_lowercase().contains(&replay_hash)
        });
        let lb_id = score
            .as_ref()
            .map(|s| text(&s["leaderboardId"]))
            .filter(|s| !s.is_empty());
        if want_song {
            if let Some(id) = &lb_id {
                self.card_leaderboard(id);
            }
        }
        // BeatSaver's entry by the hash: its key and mapper.
        let bs = hash.as_ref().and_then(|h| self.beatsaver_entry(h));
        let si = session.clone().unwrap_or(Value::Null);
        let s = |k: &str| {
            score
                .as_ref()
                .map(|s| text(&s["song"][k]))
                .filter(|t| !t.is_empty())
        };
        let si_text = |k: &str| Some(text(&si[k])).filter(|t| !t.is_empty());
        let name = s("name")
            .or_else(|| si_text("songName"))
            .unwrap_or_default();
        let sub_name = s("subName").or_else(|| si_text("songSubName"));
        let author = s("author").or_else(|| si_text("songAuthor"));
        let mapper = s("mapper")
            .or_else(|| bs.as_ref().and_then(|b| b.1.clone()))
            .or_else(|| si_text("mapper"));
        let key = bs.as_ref().and_then(|b| b.0.clone());
        let sub = [sub_name.clone(), author.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let d = score
            .as_ref()
            .map(|s| s["difficulty"].clone())
            .unwrap_or(Value::Null);
        let site = "https://beatleader.com";
        let song_link = lb_id
            .as_ref()
            .map(|id| (format!("{site}/leaderboard/global/{id}"), true))
            .or_else(|| {
                key.as_ref()
                    .map(|k| (format!("https://beatsaver.com/maps/{k}"), false))
            });
        let song = (!name.is_empty()).then(|| {
            let mut badges = Vec::new();
            let diff = difficulty_badge(&difficulty);
            if diff.is_some() || !difficulty.is_empty() {
                badges.push(Badge {
                    text: diff.map_or(difficulty.clone(), |d| d.0.to_owned()),
                    tip: String::new(),
                    kind: diff.map_or(BadgeKind::Plain, |d| BadgeKind::Color(d.1)),
                });
            }
            if !mode.is_empty() && mode != "Standard" {
                badges.push(Badge {
                    text: mode.clone(),
                    tip: String::new(),
                    kind: BadgeKind::Plain,
                });
            }
            if let Some(label) = si_text("difficultyLabel") {
                badges.push(Badge {
                    text: label.clone(),
                    tip: label,
                    kind: BadgeKind::Plain,
                });
            }
            if let Some(stars) = num(&d["stars"]).filter(|s| *s > 0.0) {
                badges.push(Badge {
                    text: format!("★ {}", js_to_fixed(stars, 2)),
                    tip: "BeatLeader stars".into(),
                    kind: BadgeKind::Plain,
                });
            }
            match d["status"].as_u64() {
                Some(1) => badges.push(Badge {
                    text: "Nominated".into(),
                    tip: String::new(),
                    kind: BadgeKind::Plain,
                }),
                Some(2) => badges.push(Badge {
                    text: "Qualified".into(),
                    tip: String::new(),
                    kind: BadgeKind::Ranked,
                }),
                Some(3) => badges.push(Badge {
                    text: "Ranked".into(),
                    tip: String::new(),
                    kind: BadgeKind::Ranked,
                }),
                _ => {}
            }
            if outdated {
                badges.push(Badge {
                    text: "Different map version".into(),
                    tip: "The map was updated and differs from the one the play was made on".into(),
                    kind: BadgeKind::Warn,
                });
            }
            let bits = d["type"].as_u64().unwrap_or(0);
            let types = MAP_TYPES
                .iter()
                .filter(|t| bits & t.0 != 0)
                .map(|t| MapType {
                    name: t.1.to_owned(),
                    tip: format!("{}: {}", t.1, t.2),
                    fg: t.3,
                    bg: t.4,
                    icon: t.5,
                })
                .collect();
            let mut links = Vec::new();
            if let Some((url, bl)) = &song_link {
                links.push(Link {
                    icon: "trophy",
                    label: if *bl { "Leaderboard" } else { "BeatSaver" }.into(),
                    url: url.clone(),
                });
                if *bl {
                    if let Some(k) = &key {
                        links.push(Link {
                            icon: "up-right",
                            label: "BeatSaver".into(),
                            url: format!("https://beatsaver.com/maps/{k}"),
                        });
                    }
                }
            }
            let mut lines = Vec::new();
            if let Some(m) = &mapper {
                lines.push(vec![("Mapped by ".to_owned(), false), (m.clone(), true)]);
            }
            Card {
                round: false,
                title: name.clone(),
                title_url: song_link.as_ref().map(|l| l.0.clone()),
                sub: vec![Seg::Text(sub.clone())],
                types,
                badges,
                map_stats: self.map_stats(&d, &si),
                stats: Vec::new(),
                lines,
                links,
            }
        });
        // No player card in a map preview.
        let profile = self.card.player.clone();
        let shown = profile.clone().or_else(|| {
            replay
                .as_ref()
                .filter(|r| !text(&r["playerName"]).is_empty())
                .map(|r| serde_json::json!({"name": r["playerName"], "id": r["playerId"]}))
        });
        let player = shown.filter(|_| !preview).map(|p| {
            let link = profile.as_ref().map(|p| {
                format!(
                    "{site}/u/{}",
                    Some(text(&p["alias"]))
                        .filter(|a| !a.is_empty())
                        .unwrap_or_else(|| text(&p["id"]))
                )
            });
            let country = text(&p["country"]);
            let mut sub = Vec::new();
            let mut rank = Vec::new();
            if !country.is_empty() {
                sub.push(Seg::Flag(country.to_lowercase()));
                rank.push(country.clone());
            }
            if let Some(r) = num(&p["rank"]).filter(|r| *r != 0.0) {
                rank.push(format!("#{}", thousands(r)));
            }
            if let Some(r) = num(&p["countryRank"]).filter(|r| *r != 0.0) {
                rank.push(format!("#{} {country}", thousands(r)).trim_end().to_owned());
            }
            if let Some(pp) = num(&p["pp"]).filter(|pp| *pp > 0.0) {
                rank.push(format!("{}pp", js_to_fixed(pp, 2)));
            }
            sub.push(Seg::Text(rank.join(" · ")));
            let mods: Vec<String> = score
                .as_ref()
                .map(|s| text(&s["modifiers"]))
                .or_else(|| replay.as_ref().map(|r| text(&r["modifiers"])))
                .unwrap_or_default()
                .split(',')
                .filter(|m| !m.is_empty())
                .map(str::to_owned)
                .collect();
            let mut badges: Vec<Badge> = mods
                .iter()
                .map(|m| Badge {
                    text: m.clone(),
                    tip: modifier_tip(m),
                    kind: BadgeKind::Plain,
                })
                .collect();
            if score
                .as_ref()
                .is_some_and(|s| s["fullCombo"].as_bool() == Some(true))
            {
                badges.push(Badge {
                    text: "FC".into(),
                    tip: String::new(),
                    kind: BadgeKind::Ranked,
                });
            }
            if replay
                .as_ref()
                .is_some_and(|r| r["leftHanded"].as_bool() == Some(true))
            {
                badges.push(Badge {
                    text: "Left-handed".into(),
                    tip: String::new(),
                    kind: BadgeKind::Plain,
                });
            }
            let mut stats = Vec::new();
            let mut stat = |label: &str, value: String, class: StatClass| {
                if !value.is_empty() {
                    stats.push(Stat {
                        label: label.to_owned(),
                        value,
                        class,
                    });
                }
            };
            if let Some(sc) = &score {
                let n = |k: &str| num(&sc[k]);
                stat(
                    "Accuracy",
                    format!("{}%", js_to_fixed(n("accuracy").unwrap_or(0.0) * 100.0, 2)),
                    StatClass::Plain,
                );
                stat(
                    "PP",
                    n("pp")
                        .filter(|p| *p > 0.0)
                        .map_or("-".into(), |p| js_to_fixed(p, 2)),
                    StatClass::Pp,
                );
                stat(
                    "Rank",
                    n("rank")
                        .filter(|r| *r != 0.0)
                        .map_or(String::new(), |r| format!("#{}", thousands(r))),
                    StatClass::Plain,
                );
                stat(
                    "Score",
                    thousands(
                        n("modifiedScore")
                            .filter(|v| *v != 0.0)
                            .or(n("baseScore"))
                            .unwrap_or(0.0),
                    ),
                    StatClass::Plain,
                );
                stat(
                    "FC accuracy",
                    n("fcAccuracy")
                        .filter(|v| *v != 0.0)
                        .map_or(String::new(), |v| format!("{}%", js_to_fixed(v * 100.0, 2))),
                    StatClass::Plain,
                );
                stat(
                    "Max combo",
                    n("maxCombo")
                        .filter(|v| *v != 0.0)
                        .map_or(String::new(), |v| text(&serde_json::json!(v))),
                    StatClass::Plain,
                );
                let misses = n("missedNotes").unwrap_or(0.0);
                stat(
                    "Misses",
                    text(&sc["missedNotes"]),
                    if misses != 0.0 {
                        StatClass::Bad
                    } else {
                        StatClass::Good
                    },
                );
                let bad = n("badCuts").unwrap_or(0.0);
                stat(
                    "Bad cuts",
                    text(&sc["badCuts"]),
                    if bad != 0.0 {
                        StatClass::Bad
                    } else {
                        StatClass::Good
                    },
                );
                if n("bombCuts").is_some_and(|v| v != 0.0) {
                    stat("Bombs", text(&sc["bombCuts"]), StatClass::Bad);
                }
                if n("wallsHit").is_some_and(|v| v != 0.0) {
                    stat("Walls", text(&sc["wallsHit"]), StatClass::Bad);
                }
                stat("Pauses", text(&sc["pauses"]), StatClass::Plain);
            } else if let Some(r) = &replay {
                stat(
                    "Score",
                    num(&r["score"])
                        .filter(|v| *v != 0.0)
                        .map_or(String::new(), thousands),
                    StatClass::Plain,
                );
            }
            let mut lines = Vec::new();
            if let Some(t) = score.as_ref().and_then(|s| num(&s["timeset"])) {
                lines.push(vec![
                    ("Played ".to_owned(), false),
                    (date_text(t as i64), true),
                ]);
            }
            if let Some(r) = &replay {
                let hmd = text(&r["hmd"])
                    .replace("\"\"", " ")
                    .replace('"', "")
                    .trim()
                    .to_owned();
                if !hmd.is_empty() {
                    lines.push(vec![("On ".to_owned(), false), (hmd, true)]);
                }
                let gv = text(&r["gameVersion"]);
                if !gv.is_empty() {
                    let platform = text(&r["platform"]);
                    lines.push(vec![(
                        format!(
                            "Beat Saber {}{}",
                            gv.split('_').next().unwrap_or(""),
                            if platform.is_empty() {
                                String::new()
                            } else {
                                format!(" · {platform}")
                            }
                        ),
                        false,
                    )]);
                }
            }
            let links = link
                .iter()
                .map(|u| Link {
                    icon: "user",
                    label: "Profile".into(),
                    url: u.clone(),
                })
                .collect();
            Card {
                round: true,
                title: text(&p["name"]),
                title_url: link,
                sub,
                types: Vec::new(),
                badges,
                map_stats: Vec::new(),
                stats,
                lines,
                links,
            }
        });
        Cards { song, player }
    }

    /// As the website's leaderboard page lists them.
    fn map_stats(&self, d: &Value, si: &Value) -> Vec<StatLine> {
        let mut out = Vec::new();
        let has_d = !d.is_null();
        let part = |label: &str, v: String, tip: &str| {
            (!v.is_empty()).then(|| StatPart {
                label: label.to_owned(),
                value: v,
                after: false,
                tip: tip.to_owned(),
            })
        };
        let after = |v: String, label: &str, tip: &str| {
            (!v.is_empty()).then(|| StatPart {
                label: label.to_owned(),
                value: v,
                after: true,
                tip: tip.to_owned(),
            })
        };
        let mut line = |icon: Option<&'static str>, parts: Vec<Option<StatPart>>| {
            let parts: Vec<StatPart> = parts.into_iter().flatten().collect();
            if !parts.is_empty() {
                out.push(StatLine { icon, parts });
            }
        };
        let dn = |k: &str| num(&d[k]).filter(|_| has_d);
        let duration = dn("duration")
            .filter(|v| *v != 0.0)
            .or_else(|| num(&si["songDuration"]));
        if let Some(t) = duration.filter(|t| *t != 0.0) {
            line(
                Some("clock"),
                vec![part("Duration: ", crate::ui::format_seconds(t), "")],
            );
        }
        let notes = if has_d {
            dn("notes")
        } else {
            num(&si["notes"])
        };
        if let Some(n) = notes.filter(|n| *n != 0.0) {
            line(
                Some("svg:notecount"),
                vec![
                    part("Notes: ", value(Some(n), 0), ""),
                    dn("nps")
                        .filter(|v| *v != 0.0)
                        .and_then(|v| after(value(Some(v), 2), "NPS", "Notes per second")),
                ],
            );
        }
        let bpm = self
            .card
            .lb
            .and_then(|l| l.0)
            .filter(|b| *b != 0.0)
            .or_else(|| num(&si["bpm"]));
        if let Some(b) = bpm.filter(|b| *b != 0.0) {
            line(
                Some("svg:metronome-solid"),
                vec![
                    part("BPM: ", value(Some(b), 0), ""),
                    dn("peakSustainedEBPM").filter(|v| *v != 0.0).and_then(|v| {
                        after(
                            value(Some(v), 0),
                            "peak EBPM",
                            "Peak sustained effective BPM",
                        )
                    }),
                ],
            );
        }
        let njs = if has_d { dn("njs") } else { num(&si["njs"]) };
        if let Some(njs) = njs.filter(|n| *n != 0.0) {
            let offset = if has_d {
                dn("noteJumpStartBeatOffset").unwrap_or(0.0)
            } else {
                num(&si["njsOffset"]).unwrap_or(0.0)
            };
            let jd = bpm.and_then(|b| default_jump_distance(b, njs, offset));
            line(
                Some("svg:njs"),
                vec![
                    part("NJS: ", value(Some(njs), 2), ""),
                    jd.and_then(|jd| {
                        after(
                            value(Some(jd), 2),
                            "default JD",
                            &format!(
                                "Default map jump distance ({} offset)",
                                value(Some(offset), 2)
                            ),
                        )
                    }),
                ],
            );
        }
        if let Some(v) = dn("bombs").filter(|v| *v != 0.0) {
            line(Some("bomb"), vec![part("Bombs: ", value(Some(v), 0), "")]);
        }
        if let Some(v) = dn("chains").filter(|v| *v != 0.0) {
            line(
                Some("link"),
                vec![part("Chain links: ", value(Some(v), 0), "")],
            );
        }
        if let Some(v) = dn("sliders").filter(|v| *v != 0.0) {
            line(
                Some("svg:arcs"),
                vec![part("Arcs: ", value(Some(v), 0), "")],
            );
        }
        if let Some(v) = dn("walls").filter(|v| *v != 0.0) {
            let st = self.card.lb;
            line(
                Some("svg:obstacle"),
                vec![
                    part("Obstacles: ", value(Some(v), 0), ""),
                    st.and_then(|s| s.1).filter(|c| *c != 0.0).and_then(|c| {
                        part(
                            "Crouch: ",
                            value(Some(c), 0),
                            "How many walls that require squatting to pass in a map",
                        )
                    }),
                    st.and_then(|s| s.2).filter(|c| *c != 0.0).and_then(|c| {
                        part(
                            "Dodge: ",
                            value(Some(c), 0),
                            "How many walls that require moving side to side to pass in a map",
                        )
                    }),
                ],
            );
        }
        let lin = dn("linearPercentage").filter(|v| *v != 0.0);
        let multi = dn("multiRating").filter(|v| *v != 0.0);
        if lin.is_some() || multi.is_some() {
            line(Some("svg:linear-solid"), vec![
                lin.and_then(|v| part("Linearity: ", value(Some(v * 100.0), 2) + "%", "How linear the map is (ie. what is the fraction of the map notes on the same line)")),
                multi.and_then(|v| part("Multi Hits: ", value(Some(v * 100.0), 2) + "%", "Percentage of multi note hits in a map")),
            ]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_as_the_page() {
        assert_eq!(super::value(Some(1234567.0), 0), "1,234,567");
        assert_eq!(super::value(Some(4.159), 2), "4.16");
        assert_eq!(super::value(Some(727.0), 0), "727");
        assert_eq!(super::thousands(652451.0), "652 451");
        assert_eq!(super::thousands(12.0), "12");
        // 2026-11-22 00:00 UTC
        assert_eq!(super::date_text(1_795_305_600), "Nov 22, 2026");
        // 60 / 130 x (2 + 0.1) x 17 x 2: the half jump halved once, then the offset.
        let jd = super::default_jump_distance(130.0, 17.0, 0.1).unwrap();
        assert!((jd - 32.953846154).abs() < 1e-6, "{jd}");
    }
}
