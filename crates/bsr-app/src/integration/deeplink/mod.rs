//! The app's links: `beatleader-replays://open?<query>`, `<query>` as in a replay page link
//! (replayer.beatleader.com/?<query>). Links come from web pages, so they are checked against a whitelist before
//! anything loads: the page's own parameters, each value of its own shape, URLs only https on the known hosts, never a
//! local path (files come through the system's file handlers). A bad load parameter, a command-line switch or a
//! setting refuses the link; test switches, repeated parameters, bad viewer values and unknown names are dropped with
//! a reason. Every refusal says why.

use bsr_shell_core::number::js_trim;
use bsr_shell_core::query::{normalize_difficulty, parse_playlist_id, Params};

pub const SCHEME: &str = "beatleader-replays";
/// Bytes.
pub const MAX_LEN: usize = 8 * 1024;

/// For `link` / `bsor`: BeatLeader's replay CDNs (scores and attempts), Discord's CDN and BeatLeader's proxy for it.
pub const REPLAY_HOSTS: [&str; 8] = [
    "cdn.replays.beatleader.com",
    "cdn.replays.beatleader.xyz",
    "cdn.replays.beatleader.net",
    "cdn.otherreplays.beatleader.com",
    "cdn.otherreplays.beatleader.xyz",
    "cdn.otherreplays.beatleader.net",
    "discord.beatleader.pro",
    "cdn.discordapp.com",
];
/// For `map` / `mapLink`: BeatSaver's CDNs, BeatLeader's song mirror.
pub const ZIP_HOSTS: [&str; 4] = [
    "r2cdn.beatsaver.com",
    "cdn.beatsaver.com",
    "cdn.songs.beatleader.xyz",
    "cdn.songs.beatleader.com",
];

/// query.js DROPPED_PARAMS, the debug forms and the live mock's socket and login.
const TEST_SWITCHES: [&str; 16] = [
    "liveSocket",
    "as",
    "overlay",
    "bench",
    "benchEnd",
    "diag",
    "wasm",
    "setupSlice",
    "gameSettings",
    "t",
    "gpuLimits",
    "bundles",
    "vivify",
    "swap",
    "watch",
    "rawHead",
];
/// A video from any host: refused.
const CINEMA_OVERRIDES: [&str; 3] = ["cinemaVideo", "cinemaYt", "cinemaProxy"];

/// The whitelisted parameters in the link's order (the first of each name, values normalized), and the dropped ones
/// with why.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub params: Params,
    pub dropped: Vec<(String, String)>,
}

impl Link {
    /// None: nothing to open (the app comes to the front).
    pub fn load(&self) -> Option<bsr_shell_core::query::Load> {
        bsr_shell_core::query::load_of(&self.params)
    }
}

/// The scheme, any case.
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    t.len() > SCHEME.len()
        && t.as_bytes()[SCHEME.len()] == b':'
        && t[..SCHEME.len()].eq_ignore_ascii_case(SCHEME)
}

pub fn app_link(query: &str) -> String {
    format!(
        "{SCHEME}://open?{}",
        query.strip_prefix('?').unwrap_or(query)
    )
}

/// `https://replayer.beatleader.com/?<query>` as an app link.
pub fn app_link_of_page(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://replayer.beatleader.com/")?;
    let query = rest.strip_prefix('?')?;
    (!query.is_empty()).then(|| app_link(query))
}

enum Kind {
    /// What to load: a bad value refuses the link.
    Load,
    /// The viewer's per-link values: a bad value is dropped.
    Viewer,
}

fn digits(v: &str, max: usize) -> Result<String, String> {
    (!v.is_empty() && v.len() <= max && v.bytes().all(|b| b.is_ascii_digit()))
        .then(|| v.to_owned())
        .ok_or_else(|| format!("not a number of 1-{max} digits"))
}

fn letters(v: &str) -> Result<String, String> {
    (!v.is_empty() && v.len() <= 32 && v.bytes().all(|b| b.is_ascii_alphabetic()))
        .then(|| v.to_owned())
        .ok_or_else(|| "not 1-32 letters".to_owned())
}

/// Drive letters, UNC shares (Windows would authenticate to that server with the user's credentials), POSIX and home
/// paths.
fn is_path(v: &str) -> bool {
    let b = v.as_bytes();
    v.starts_with('/')
        || v.starts_with('~')
        || v.starts_with("\\\\")
        || v.starts_with("//")
        || (b.len() >= 2
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b.len() == 2 || b[2] == b'\\' || b[2] == b'/'))
}

/// An https URL on one of `hosts` whose path ends in one of `ends`: the URL as given, or why not.
pub fn check_url(v: &str, hosts: &[&str], ends: &[&str]) -> Result<String, String> {
    if is_path(v) {
        return Err("a local path".into());
    }
    let lower = v.to_ascii_lowercase();
    if lower.starts_with("file:") {
        return Err("a file: URL".into());
    }
    if !lower.starts_with("https://") {
        return Err(match url::Url::parse(v) {
            Ok(u) if u.scheme() != "https" => format!("{}: URL, not https", u.scheme()),
            Ok(_) => "not an https:// URL".into(),
            Err(e) => format!("not a URL ({e})"),
        });
    }
    // Checked as written, before the parser decodes or drops them.
    let raw = &v["https://".len()..];
    let authority = &raw[..raw.find(['/', '?', '#']).unwrap_or(raw.len())];
    if authority.contains('%') {
        return Err("a percent-encoded host".into());
    }
    if authority.contains('@') {
        return Err("user info in the URL".into());
    }
    let url = url::Url::parse(v).map_err(|e| format!("not a URL ({e})"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("user info in the URL".into());
    }
    let host = match url.host() {
        Some(url::Host::Domain(d)) => d.to_ascii_lowercase(),
        Some(url::Host::Ipv4(_)) | Some(url::Host::Ipv6(_)) => {
            return Err("an IP address, not a host name".into())
        }
        None => return Err("no host".into()),
    };
    // An explicit :443 passes: the parser drops it.
    if url.port().is_some() {
        return Err("a port in the URL".into());
    }
    if !hosts.contains(&host.as_str()) {
        return Err(format!(
            "the host {host} is not one of the app's ({})",
            hosts.join(", ")
        ));
    }
    let path = url.path().to_ascii_lowercase();
    if !ends.iter().any(|e| path.ends_with(e)) {
        return Err(format!("the path does not end in {}", ends.join(" or ")));
    }
    Ok(v.to_owned())
}

fn number(v: &str) -> Result<f64, String> {
    let n = bsr_shell_core::number::js_parse_float(v);
    n.is_finite()
        .then_some(n)
        .ok_or_else(|| "not a number".into())
}

/// query.js loadOf's lone `map`: a hash (40 hex digits) or a BeatSaver key (1-8).
fn is_map_id(v: &str) -> bool {
    matches!(v.len(), 1..=8 | 40) && v.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The kind and the normalized value, or why not; None: not on the whitelist.
fn check(
    key: &str,
    v: &str,
    known_pack: &dyn Fn(&str) -> bool,
) -> Option<(Kind, Result<String, String>)> {
    let v = js_trim(v);
    Some(match key {
        "live" => (
            Kind::Load,
            bsr_shell_live::channel::live_player_id(v)
                .ok_or_else(|| "not a channel id (1-32 letters, digits, _ or -)".into()),
        ),
        "liveDelay" => (Kind::Viewer, number(v).map(|_| v.to_owned())),
        // query.js loadOf's other players' names: scoreIdBL, characteristic, replayUrl
        "scoreId" | "scoreIdBL" => (Kind::Load, digits(v, 20)),
        "playerID" => (Kind::Load, digits(v, 25)),
        "id" => (
            Kind::Load,
            ((1..=8).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| v.to_owned())
                .ok_or_else(|| "not a BeatSaver key (1-8 hex digits)".into()),
        ),
        "hash" => {
            let h = if v.len() > 13
                && v.get(..13)
                    .is_some_and(|p| p.eq_ignore_ascii_case("custom_level_"))
            {
                &v[13..]
            } else {
                v
            };
            (
                Kind::Load,
                (h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    .then(|| h.to_owned())
                    .ok_or_else(|| "not a map hash (40 hex digits)".into()),
            )
        }
        "playlist" => (
            Kind::Load,
            if v.contains(':') && !v.to_ascii_lowercase().starts_with("https://") {
                Err("not a playlist id, guid or https link".into())
            } else {
                parse_playlist_id(v).ok_or_else(|| "not a playlist id, guid or link".into())
            },
        ),
        "difficulty" => (
            Kind::Load,
            normalize_difficulty(v)
                .map(str::to_owned)
                .ok_or_else(|| "not a difficulty".into()),
        ),
        "mode" | "characteristic" | "context" => (Kind::Load, letters(v)),
        "link" | "replayUrl" => (
            Kind::Load,
            check_url(v, &REPLAY_HOSTS, &[".bsor", ".bsortemp", ".tarf"]),
        ),
        "bsor" => (
            Kind::Load,
            check_url(v, &REPLAY_HOSTS, &[".bsor", ".bsortemp"]),
        ),
        "tarfPath" | "tarfpath" => (Kind::Load, check_url(v, &REPLAY_HOSTS, &[".tarf"])),
        // a lone map: its hash or key as well
        "map" if is_map_id(v) => (Kind::Load, Ok(v.to_owned())),
        "map" | "mapLink" => (Kind::Load, check_url(v, &ZIP_HOSTS, &[".zip"])),
        "hsvConfig" => (Kind::Viewer, digits(v, 12)),
        "time" => (
            Kind::Viewer,
            number(v).and_then(|n| {
                if n >= 0.0 {
                    Ok(v.to_owned())
                } else {
                    Err("a negative time".into())
                }
            }),
        ),
        "speed" => (
            Kind::Viewer,
            number(v).and_then(|n| {
                if (0.0..=200.0).contains(&n) {
                    Ok(v.to_owned())
                } else {
                    Err("not 0-200 %".into())
                }
            }),
        ),
        "jd" => (
            Kind::Viewer,
            bsr_shell_play::settings_apply::query_jd(Some(v))
                .map(|_| v.to_owned())
                .ok_or_else(|| "not a jump distance (5-50)".into()),
        ),
        "cpx" | "cpy" | "cpz" | "crx" | "cry" | "cfov" => {
            (Kind::Viewer, number(v).map(|_| v.to_owned()))
        }
        "forceFpv" => (
            Kind::Viewer,
            (v == "1" || v == "true")
                .then(|| v.to_owned())
                .ok_or_else(|| "not 1 or true".into()),
        ),
        "whole" => (
            Kind::Viewer,
            (v == "1")
                .then(|| v.to_owned())
                .ok_or_else(|| "not 1".into()),
        ),
        "mirror" => (
            Kind::Viewer,
            (v == "0")
                .then(|| v.to_owned())
                .ok_or_else(|| "not 0".into()),
        ),
        "env" => (
            Kind::Viewer,
            (v == "classic" || known_pack(v))
                .then(|| v.to_owned())
                .ok_or_else(|| "not one of the app's environments".into()),
        ),
        // query.js viewOf; it leaves unknown `hide` names out.
        "zen" => (
            Kind::Viewer,
            ["1", "true", "yes", "on"]
                .contains(&v.to_ascii_lowercase().as_str())
                .then(|| v.to_owned())
                .ok_or_else(|| "not 1, true, yes or on".into()),
        ),
        "zenWalls" => (
            Kind::Viewer,
            bsr_shell_core::query::ZenWalls::from_link(v)
                .is_some()
                .then(|| v.to_owned())
                .ok_or_else(|| "not none, decor, all or nonInteractable".into()),
        ),
        "hide" => (
            Kind::Viewer,
            (v.len() <= 128
                && v.split(',')
                    .all(|n| js_trim(n).bytes().all(|b| b.is_ascii_alphabetic())))
            .then(|| v.to_owned())
            .ok_or_else(|| "not a list of object kinds".into()),
        ),
        "hud" => (
            Kind::Viewer,
            ["0", "1", "true", "false"]
                .contains(&v.to_ascii_lowercase().as_str())
                .then(|| v.to_owned())
                .ok_or_else(|| "not 0, 1, true or false".into()),
        ),
        "stream" => (
            Kind::Viewer,
            (v == "1" || v.eq_ignore_ascii_case("true"))
                .then(|| v.to_owned())
                .ok_or_else(|| "not 1 or true".into()),
        ),
        // ReeSabers: preset ids, or a whole setup (reesabers-setup.js parseReesaberParam / parseReesetupParam).
        "reesaber" => (
            Kind::Viewer,
            (v.len() <= 256 && !bsr_shell_reesabers::parse_reesaber_param(Some(v)).is_empty())
                .then(|| v.to_owned())
                .ok_or_else(|| "not presets (<id>[.<fileId>], comma-separated)".into()),
        ),
        "reesetup" => {
            use bsr_shell_reesabers::{parse_reesetup_param, Reesetup, UNREADABLE_LINK};
            let ok = matches!(
                parse_reesetup_param(Some(v)),
                Some(Reesetup::Source(_) | Reesetup::Setup(_))
            );
            (
                Kind::Viewer,
                ok.then(|| v.to_owned())
                    .ok_or_else(|| UNREADABLE_LINK.into()),
            )
        }
        _ => return None,
    })
}

/// A character a browser never leaves unencoded in a link.
fn bad_char(c: char) -> Option<&'static str> {
    match c {
        '\\' => Some("a backslash"),
        c if c.is_control() => Some("a control character"),
        ' ' => Some("a space"),
        '"' | '\'' | '`' => Some("a quote"),
        '<' | '>' => Some("an angle bracket"),
        c if !c.is_ascii() => Some("a character outside ASCII"),
        _ => None,
    }
}

/// `known_pack`: whether an `env` names one of the app's environment packs (`classic` always passes).
pub fn parse(link: &str, known_pack: &dyn Fn(&str) -> bool) -> Result<Link, String> {
    let link = link.trim();
    if link.len() > MAX_LEN {
        return Err(format!(
            "the link is {} bytes, over the {} KB limit",
            link.len(),
            MAX_LEN / 1024
        ));
    }
    if let Some(why) = link.chars().find_map(bad_char) {
        return Err(format!("{why} in the link"));
    }
    if !is_link(link) {
        return Err(format!("not a {SCHEME}: link"));
    }
    let url = url::Url::parse(link).map_err(|e| format!("not a URL ({e})"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("user info in the link".into());
    }
    if url.port().is_some() {
        return Err("a port in the link".into());
    }
    match url.host() {
        Some(url::Host::Domain(h)) if h.eq_ignore_ascii_case("open") => {}
        _ => return Err(format!("only {SCHEME}://open?<query> links are taken")),
    }
    // Old Edge and IE append a "/" to custom-scheme links.
    if !matches!(url.path(), "" | "/") {
        return Err(format!(
            "a path in the link ({}): only {SCHEME}://open?<query>",
            url.path()
        ));
    }
    let mut dropped = Vec::new();
    if url.fragment().is_some() {
        dropped.push(("#".to_owned(), "a fragment".to_owned()));
    }
    let mut params = Params::default();
    for (k, v) in Params::parse(url.query().unwrap_or("")).0 {
        for (what, text) in [("name", &k), ("value", &v)] {
            if let Some(c) = text.chars().find(|c| *c == '\\' || c.is_control()) {
                return Err(format!(
                    "{} in the {what} of {k}",
                    bad_char(c).unwrap_or("a control character")
                ));
            }
        }
        if params.get(&k).is_some()
            || dropped
                .iter()
                .any(|(d, why)| *d == k && why.starts_with("dropped:"))
        {
            dropped.push((k.clone(), "a second copy: the first wins".into()));
            continue;
        }
        if k.starts_with('-') {
            return Err(format!(
                "{k} is a command-line switch, never taken from a link"
            ));
        }
        if k == "set" {
            return Err("set is a command-line form, never taken from a link".into());
        }
        if CINEMA_OVERRIDES.contains(&k.as_str()) {
            return Err(format!(
                "{k} (Cinema's video from another host) is never taken from a link"
            ));
        }
        if TEST_SWITCHES.contains(&k.as_str()) {
            dropped.push((k.clone(), "a test switch".into()));
            continue;
        }
        match check(&k, &v, known_pack) {
            Some((_, Ok(value))) => params.0.push((k, value)),
            Some((Kind::Load, Err(why))) => return Err(format!("{k}: {why}")),
            Some((Kind::Viewer, Err(why))) => dropped.push((k.clone(), format!("dropped: {why}"))),
            None if bsr_shell_core::settings::defaults(
                bsr_shell_core::settings::Device::DESKTOP,
            )
            .iter()
            .any(|(s, _)| *s == k) =>
            {
                return Err(format!("{k} is a setting, never taken from a link"))
            }
            None => dropped.push((k.clone(), "not a link parameter".into())),
        }
    }
    // with a bsor or a TARF recording the map is a file to download (a bare name would be a local path)
    if params.get("bsor").is_some() && params.get("map").is_some_and(is_map_id) {
        return Err("map: with bsor, not a zip link".into());
    }
    let tarf = params.get("tarfPath").or_else(|| params.get("tarfpath"));
    if tarf.is_some() && params.get("map").is_some_and(is_map_id) {
        return Err("map: with tarfPath, not a zip link".into());
    }
    Ok(Link { params, dropped })
}

#[cfg(test)]
mod fixtures;

#[cfg(test)]
mod tests {
    use super::*;
    use bsr_shell_core::query::{Load, MapSource, ObjectKind, ZenWalls};

    fn packs(p: &str) -> bool {
        ["weave", "bts", "billie"].contains(&p)
    }

    fn ok(link: &str) -> Link {
        parse(link, &packs).unwrap_or_else(|e| panic!("{link}: refused ({e})"))
    }

    fn refused(link: &str) -> String {
        match parse(link, &packs) {
            Err(e) => e,
            Ok(l) => panic!("{link}: accepted ({l:?})"),
        }
    }

    #[test]
    fn the_page_forms() {
        assert_eq!(
            ok("beatleader-replays://open?scoreId=4863480").load(),
            Some(Load::Score {
                score_id: "4863480".into(),
                playlist: None
            })
        );
        assert_eq!(
            ok("BEATLEADER-REPLAYS://OPEN?scoreId=1").load(),
            Some(Load::Score {
                score_id: "1".into(),
                playlist: None
            }),
            "any case"
        );
        assert_eq!(
            ok("beatleader-replays://open/?scoreId=1").params.to_query(),
            "scoreId=1",
            "a trailing slash"
        );
        let l = ok("beatleader-replays://open?link=https%3A%2F%2Fcdn.replays.beatleader.xyz%2F1-2-ExpertPlus-Standard-AB.bsor&playlist=96124");
        assert_eq!(
            l.load(),
            Some(Load::Link {
                link: "https://cdn.replays.beatleader.xyz/1-2-ExpertPlus-Standard-AB.bsor".into(),
                playlist: Some("96124".into())
            })
        );
        assert!(ok("beatleader-replays://open?link=https://cdn.otherreplays.beatleader.com/attempt.bsortemp").load().is_some(), "an attempt");
        assert!(ok("beatleader-replays://open?link=https://cdn.discordapp.com/attachments/1/2/r.bsor?ex=1%26is=2").load().is_some(), "discord");
        let files = ok("beatleader-replays://open?map=https://r2cdn.beatsaver.com/abc.zip&bsor=https://cdn.replays.beatleader.com/x.bsor").load();
        assert_eq!(
            files,
            Some(Load::Files {
                map: "https://r2cdn.beatsaver.com/abc.zip".into(),
                bsor: "https://cdn.replays.beatleader.com/x.bsor".into()
            })
        );
        assert_eq!(ok("beatleader-replays://open?hash=custom_level_ABCDEF0123456789ABCDEF0123456789ABCDEF01&difficulty=expert%2B&mode=Standard").load(), Some(Load::Preview { source: MapSource::Hash("abcdef0123456789abcdef0123456789abcdef01".into()), difficulty: Some("ExpertPlus".into()), mode: Some("Standard".into()) }));
        assert_eq!(
            ok("beatleader-replays://open?id=3f2a1&scoreId=9").load(),
            Some(Load::MapScore {
                score_id: "9".into(),
                source: MapSource::Key("3f2a1".into()),
                difficulty: None,
                mode: None
            })
        );
        assert_eq!(
            ok("beatleader-replays://open?playlist=0f7f4c1e-2c8d-4b4a-9b1e-3f1d2c3b4a5e").load(),
            Some(Load::Playlist {
                playlist: "0f7f4c1e2c8d4b4a9b1e3f1d2c3b4a5e".into()
            })
        );
        assert_eq!(
            ok("beatleader-replays://open?playlist=https://beatleader.com/playlist/77")
                .params
                .get("playlist"),
            Some("77")
        );
        let p = ok("beatleader-replays://open?id=3f2a1&playerID=76561198&difficulty=Hard&mode=Lawless&context=nomods").load();
        assert!(matches!(p, Some(Load::PlayerScore { .. })), "{p:?}");
        let v = ok("beatleader-replays://open?scoreId=5&time=61250&speed=150&jd=18.5&cpx=0.000&cpy=1.750&cpz=-2.5&crx=0.1&cry=-0.2&cfov=60&forceFpv=true&env=bts&hsvConfig=12&whole=1&mirror=0");
        assert_eq!(v.params.0.len(), 15, "{v:?}");
        assert!(
            ok("beatleader-replays://open?link=https://cdn.replays.beatleader.xyz:443/a.bsor")
                .load()
                .is_some(),
            "https's own port"
        );
        assert!(v.dropped.is_empty(), "{v:?}");
        assert_eq!(
            ok("beatleader-replays://open?mapLink=https://cdn.songs.beatleader.xyz/x.zip").load(),
            Some(Load::Preview {
                source: MapSource::Zip("https://cdn.songs.beatleader.xyz/x.zip".into()),
                difficulty: None,
                mode: None
            })
        );
        assert_eq!(
            ok("beatleader-replays://open").load(),
            None,
            "nothing: the app comes to the front"
        );
        assert_eq!(ok("beatleader-replays://open?").params.0.len(), 0);
        let z = ok("beatleader-replays://open?hash=abcdef0123456789abcdef0123456789abcdef01&zen=1&zenWalls=decor&hide=notes,Walls,unknown&hud=0&stream=1");
        assert!(z.dropped.is_empty(), "{z:?}");
        assert_eq!(z.params.to_query(), "hash=abcdef0123456789abcdef0123456789abcdef01&zen=1&zenWalls=decor&hide=notes%2CWalls%2Cunknown&hud=0&stream=1");
        let v = bsr_shell_core::query::view_of(&z.params);
        assert_eq!(
            (v.zen, v.zen_walls, v.hide.clone(), v.hud, v.stream),
            (
                true,
                Some(ZenWalls::Decor),
                vec![ObjectKind::Notes, ObjectKind::Walls],
                Some(false),
                true
            )
        );
        let d = ok("beatleader-replays://open?scoreId=1&zen=2&zenWalls=some&hide=notes;rm&hud=maybe&stream=yes");
        let names: Vec<&str> = d.dropped.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, ["zen", "zenWalls", "hide", "hud", "stream"], "{d:?}");
        for walls in ["nonInteractable", "noninteractable"] {
            let w = ok(&format!(
                "beatleader-replays://open?scoreId=1&zenWalls={walls}"
            ));
            assert!(w.dropped.is_empty(), "{w:?}");
            assert_eq!(
                bsr_shell_core::query::view_of(&w.params).zen_walls,
                Some(ZenWalls::NonInteractable)
            );
        }
    }

    #[test]
    fn other_players_names() {
        assert_eq!(
            ok("beatleader-replays://open?scoreIdBL=42").load(),
            Some(Load::Score {
                score_id: "42".into(),
                playlist: None
            })
        );
        assert_eq!(
            ok("beatleader-replays://open?replayUrl=https://cdn.replays.beatleader.com/x.bsor")
                .load(),
            Some(Load::Link {
                link: "https://cdn.replays.beatleader.com/x.bsor".into(),
                playlist: None
            })
        );
        let hash = "AB".repeat(20);
        assert_eq!(
            ok(&format!(
                "beatleader-replays://open?map={hash}&characteristic=OneSaber"
            ))
            .load(),
            Some(Load::Preview {
                source: MapSource::Hash(hash.to_lowercase()),
                difficulty: None,
                mode: Some("OneSaber".into())
            })
        );
        assert_eq!(
            ok("beatleader-replays://open?map=3F2A1").load(),
            Some(Load::Preview {
                source: MapSource::Key("3f2a1".into()),
                difficulty: None,
                mode: None
            })
        );
        assert_eq!(
            ok("beatleader-replays://open?map=https://r2cdn.beatsaver.com/abc.zip").load(),
            Some(Load::Preview {
                source: MapSource::Zip("https://r2cdn.beatsaver.com/abc.zip".into()),
                difficulty: None,
                mode: None
            })
        );
        assert!(refused("beatleader-replays://open?scoreIdBL=x").starts_with("scoreIdBL: "));
        assert!(refused("beatleader-replays://open?map=123456789").starts_with("map: "));
        assert_eq!(
            refused(
                "beatleader-replays://open?map=3f2a1&bsor=https://cdn.replays.beatleader.com/x.bsor"
            ),
            "map: with bsor, not a zip link"
        );
    }

    #[test]
    fn values_trimmed_as_query_js() {
        // loadOf / viewOf in node: U+FEFF and U+3000 are JS whitespace.
        let l = ok("beatleader-replays://open?scoreId=%EF%BB%BF123%EF%BB%BF&hide=notes%EF%BB%BF,%EF%BB%BFwalls&zen=%EF%BB%BFon");
        assert!(l.dropped.is_empty(), "{l:?}");
        assert_eq!(
            l.load(),
            Some(Load::Score {
                score_id: "123".into(),
                playlist: None
            })
        );
        let v = bsr_shell_core::query::view_of(&l.params);
        assert_eq!(
            (v.zen, v.hide),
            (true, vec![ObjectKind::Notes, ObjectKind::Walls])
        );
        let hash = "a".repeat(40);
        assert_eq!(
            ok(&format!("beatleader-replays://open?hash=%EF%BB%BF{hash}")).load(),
            Some(Load::Preview {
                source: MapSource::Hash(hash),
                difficulty: None,
                mode: None
            })
        );
        assert_eq!(
            ok("beatleader-replays://open?scoreId=%E3%80%80123").load(),
            Some(Load::Score {
                score_id: "123".into(),
                playlist: None
            })
        );
    }

    #[test]
    fn dropped_with_reasons() {
        let l = ok("beatleader-replays://open?scoreId=1&scoreId=2&t=30&bench=60&utm_source=x&speed=250&env=nowhere&forceFpv=no#frag");
        assert_eq!(l.params.to_query(), "scoreId=1", "the first scoreId wins");
        let names: Vec<&str> = l.dropped.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "#",
                "scoreId",
                "t",
                "bench",
                "utm_source",
                "speed",
                "env",
                "forceFpv"
            ]
        );
        assert!(l.dropped.iter().all(|(_, why)| !why.is_empty()));
        assert_eq!(l.dropped[1].1, "a second copy: the first wins");
        assert_eq!(l.dropped[2].1, "a test switch");
        for k in [
            "overlay",
            "diag",
            "wasm",
            "setupSlice",
            "gameSettings",
            "gpuLimits",
            "bundles",
            "vivify",
            "swap",
            "watch",
            "rawHead",
            "benchEnd",
        ] {
            let l = ok(&format!("beatleader-replays://open?scoreId=1&{k}=1"));
            assert_eq!(
                l.dropped,
                vec![(k.to_owned(), "a test switch".to_owned())],
                "{k}"
            );
        }
    }

    #[test]
    fn refused_forms() {
        let cases: &[(&str, &str)] = &[
            ("beatleader-replays://open?link=file:///C:/Users/x/a.bsor", "link: a file: URL"),
            ("beatleader-replays://open?link=FILE:///etc/a.bsor", "link: a file: URL"),
            ("beatleader-replays://open?link=smb://server/share/a.bsor", "link: smb: URL, not https"),
            ("beatleader-replays://open?link=%5C%5Cserver%5Cshare%5Ca.bsor", "a backslash in the value of link"),
            ("beatleader-replays://open?link=//server/share/a.bsor", "link: a local path"),
            ("beatleader-replays://open?link=C%3A%2FUsers%2Fx%2Fa.bsor", "link: a local path"),
            ("beatleader-replays://open?map=C%3A%5Cmaps%5Cm.zip&bsor=https://cdn.replays.beatleader.com/x.bsor", "a backslash in the value of map"),
            ("beatleader-replays://open?link=%2Fhome%2Fx%2Fa.bsor", "link: a local path"),
            ("beatleader-replays://open?link=~%2Fa.bsor", "link: a local path"),
            ("beatleader-replays://open?link=http://cdn.replays.beatleader.xyz/a.bsor", "link: http: URL, not https"),
            ("beatleader-replays://open?link=https://user:pw@cdn.replays.beatleader.xyz/a.bsor", "link: user info in the URL"),
            ("beatleader-replays://open?link=https://cdn.replays.beatleader.xyz@evil.example/a.bsor", "link: user info in the URL"),
            ("beatleader-replays://open?link=https://1.2.3.4/a.bsor", "link: an IP address, not a host name"),
            ("beatleader-replays://open?link=https://[::1]/a.bsor", "link: an IP address, not a host name"),
            ("beatleader-replays://open?link=https://cdn.replays.beatleader.xyz:8443/a.bsor", "link: a port in the URL"),
            ("beatleader-replays://open?link=https://cdn%252Ereplays.beatleader.xyz/a.bsor", "link: a percent-encoded host"),
            ("beatleader-replays://open?link=https%3A%2F%2Fcdn.replays.beatleader.xyz%252Fevil.example%2Fa.bsor", "link: a percent-encoded host"),
            ("beatleader-replays://open?link=https://example.com/a.bsor", "link: the host example.com is not one of the app's"),
            ("beatleader-replays://open?link=https://cdn.replays.beatleader.xyz/a.exe", "link: the path does not end in .bsor or .bsortemp"),
            ("beatleader-replays://open?mapLink=https://evil.example/m.zip", "mapLink: the host evil.example"),
            ("beatleader-replays://open?scoreId=12a", "scoreId: not a number"),
            ("beatleader-replays://open?hash=xyz", "hash: not a map hash"),
            ("beatleader-replays://open?hash=custom_level%C3%A9abc", "hash: not a map hash"),
            ("beatleader-replays://open?playlist=file:///x/playlist/1", "playlist: not a playlist id"),
            ("beatleader-replays://open?scoreId=1&--set=pixelRatio%3D3", "--set is a command-line switch"),
            ("beatleader-replays://open?scoreId=1&set=x", "set is a command-line form"),
            ("beatleader-replays://open?scoreId=1&cinemaVideo=https://evil.example/v.mp4", "cinemaVideo (Cinema's video from another host)"),
            ("beatleader-replays://open?scoreId=1&pixelRatio=3", "pixelRatio is a setting"),
            ("beatleader-replays://open?scoreId=1%0Ax", "a control character in the value of scoreId"),
            ("beatleader-replays://open?scoreId=1\nx", "a control character in the link"),
            ("beatleader-replays://open?scoreId=1\" --set \"x", "a quote in the link"),
            ("beatleader-replays://open?scoreId=1 --set x", "a space in the link"),
            ("beatleader-replays://open?scoreId=1\\", "a backslash in the link"),
            ("beatleader-replays://user@open?scoreId=1", "user info in the link"),
            ("beatleader-replays://open:99?scoreId=1", "a port in the link"),
            ("beatleader-replays://evil?scoreId=1", "only beatleader-replays://open?<query> links"),
            ("beatleader-replays:open?scoreId=1", "only beatleader-replays://open?<query> links"),
            ("beatleader-replays://open/x?scoreId=1", "a path in the link"),
            ("https://replayer.beatleader.com/?scoreId=1", "not a beatleader-replays: link"),
            ("beatsaver://open?scoreId=1", "not a beatleader-replays: link"),
        ];
        for (link, want) in cases {
            let got = refused(link);
            assert!(got.starts_with(want), "{link}: {got} (wanted {want})");
        }
        let long = format!(
            "beatleader-replays://open?scoreId=1&x={}",
            "a".repeat(9 * 1024)
        );
        assert!(refused(&long).contains("over the 8 KB limit"));
    }

    #[test]
    fn tarf_recordings() {
        let recording = "https://cdn.discordapp.com/attachments/1/2/match.tarf";
        let zip = "https://r2cdn.beatsaver.com/abc.zip";
        assert_eq!(
            ok(&format!(
                "beatleader-replays://open?tarfPath={recording}&map={zip}"
            ))
            .load(),
            Some(Load::Tarf {
                path: recording.into(),
                map: Some(zip.into())
            })
        );
        assert!(matches!(
            ok("beatleader-replays://open?link=https://cdn.discordapp.com/a/b/match.TARF").load(),
            Some(Load::Link { .. })
        ));
        let cases = [
            ("beatleader-replays://open?tarfPath=https://example.com/a.tarf", "tarfPath: the host example.com"),
            ("beatleader-replays://open?tarfpath=https://cdn.discordapp.com/a.bsor", "tarfpath: the path does not end in .tarf"),
            ("beatleader-replays://open?tarfPath=%2Fhome%2Fa.tarf", "tarfPath: a local path"),
            ("beatleader-replays://open?tarfPath=https://cdn.discordapp.com/a.tarf&map=abc", "map: with tarfPath, not a zip link"),
            ("beatleader-replays://open?bsor=https://cdn.discordapp.com/a.tarf&map=https://r2cdn.beatsaver.com/a.zip", "bsor: the path does not end in .bsor or .bsortemp"),
        ];
        for (link, want) in cases {
            let got = refused(link);
            assert!(got.starts_with(want), "{link}: {got} (wanted {want})");
        }
    }

    #[test]
    fn reesabers_setups_kept() {
        use bsr_shell_reesabers::{decode_setup, encode_setup, Setup};
        let doc = bsr_shell_core::json::parse(r#"{"equipped":{"leftSabers":[{"presetId":5,"fileId":7,"colorSettings":{"type":3}}],"bombs":[{"presetId":6,"fileId":8,"tweaks":{"scaleMultiplier":0.5}}]}}"#).unwrap();
        let setup = Setup::normalize(Some(&doc));
        let encoded = encode_setup(&setup);
        // the page's "Copy link", opened in the app
        let page =
            format!("https://replayer.beatleader.com/?scoreId=1&time=5000&reesetup={encoded}");
        let l = ok(&app_link_of_page(&page).unwrap());
        assert!(l.dropped.is_empty(), "{l:?}");
        assert_eq!(l.params.get("reesetup"), Some(encoded.as_str()));
        assert_eq!(decode_setup(l.params.get("reesetup").unwrap()), Some(setup));
        assert_eq!(
            l.load(),
            Some(Load::Score {
                score_id: "1".into(),
                playlist: None
            })
        );
        for v in ["player", "mine", "none"] {
            assert_eq!(
                ok(&format!("beatleader-replays://open?scoreId=1&reesetup={v}"))
                    .params
                    .get("reesetup"),
                Some(v)
            );
        }
        assert_eq!(
            ok("beatleader-replays://open?scoreId=1&reesaber=5.7,6")
                .params
                .get("reesaber"),
            Some("5.7,6")
        );
        assert_eq!(
            ok("beatleader-replays://open?scoreId=1&reesaber=5%2C6.8")
                .params
                .get("reesaber"),
            Some("5,6.8")
        );
        let d = ok("beatleader-replays://open?scoreId=1&reesaber=abc&reesetup=bogus");
        assert_eq!(d.params.to_query(), "scoreId=1");
        let names: Vec<&str> = d.dropped.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, ["reesaber", "reesetup"], "{d:?}");
        // a setup without lists, ids that aren't presets
        let d = ok("beatleader-replays://open?scoreId=1&reesetup=e30&reesaber=0.5");
        assert_eq!(d.dropped.len(), 2, "{d:?}");
        assert_eq!(
            d.dropped[0].1,
            format!("dropped: {}", bsr_shell_reesabers::UNREADABLE_LINK)
        );
        // truncated, another version, preset ids past 2^53
        let v2 = "eyJ2ZXJzaW9uIjoyLCJlcXVpcHBlZCI6eyJsZWZ0U2FiZXJzIjpbeyJwcmVzZXRJZCI6MSwiZmlsZUlkIjoyfV19fQ";
        for bad in [&encoded[..encoded.len() - 3], v2] {
            assert_eq!(
                ok(&format!(
                    "beatleader-replays://open?scoreId=1&reesetup={bad}"
                ))
                .dropped
                .len(),
                1,
                "{bad}"
            );
        }
        assert_eq!(
            ok("beatleader-replays://open?scoreId=1&reesaber=9007199254740992,5.0")
                .dropped
                .len(),
            1
        );
        let long = format!(
            "beatleader-replays://open?scoreId=1&reesaber={}",
            "1,".repeat(200)
        );
        assert_eq!(ok(&long).dropped.len(), 1);
    }

    #[test]
    fn links_made_and_recognised() {
        assert_eq!(
            app_link("scoreId=1&time=5"),
            "beatleader-replays://open?scoreId=1&time=5"
        );
        assert_eq!(
            app_link("?scoreId=1"),
            "beatleader-replays://open?scoreId=1"
        );
        assert_eq!(
            app_link_of_page("https://replayer.beatleader.com/?scoreId=7&time=1"),
            Some("beatleader-replays://open?scoreId=7&time=1".into())
        );
        assert_eq!(app_link_of_page("https://replayer.beatleader.com/"), None);
        assert_eq!(app_link_of_page("https://beatleader.com/score/1"), None);
        assert!(
            is_link("beatleader-replays://open?x")
                && is_link(" Beatleader-Replays:x")
                && !is_link("beatleader-replays")
                && !is_link("C:\\a.bsor")
                && !is_link("beatleader-replaysx://")
        );
    }

    #[test]
    fn live_channels() {
        let l = ok("beatleader-replays://open?live=nsgolova&liveDelay=3.5&liveSocket=ws://127.0.0.1:1&as=2003&stream=1");
        assert_eq!(
            l.load(),
            Some(Load::Live {
                player_id: "nsgolova".into()
            })
        );
        assert_eq!(l.params.to_query(), "live=nsgolova&liveDelay=3.5&stream=1");
        let names: Vec<&str> = l.dropped.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, ["liveSocket", "as"]);
        assert!(
            refused("beatleader-replays://open?live=a%2Fb").starts_with("live: not a channel id")
        );
        assert_eq!(
            ok("beatleader-replays://open?live=1001&liveDelay=soon").dropped[0].0,
            "liveDelay"
        );
    }
}
