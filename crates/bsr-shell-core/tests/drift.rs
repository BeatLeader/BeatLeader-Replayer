//! The drift guard: web/settings.js read as source text, so a page setting without a Rust counterpart fails even
//! before anyone regenerates the fixtures. defaults(), GAME_SETTINGS, UNITS, REMOVED and UNSUPPORTED are compared with
//! settings.rs key by key in the page's order. A literal this reader can't read fails loudly too (teach it).

use bsr_shell_core::json::Json;
use bsr_shell_core::settings;

/// `key: value` or `...NAME`.
#[derive(Debug)]
enum Entry {
    Pair(String, Value),
    Spread(String),
}

#[derive(Debug)]
enum Value {
    Lit(Json),
    Obj(Vec<Entry>),
    /// Anything else: its source text.
    Expr(String),
}

struct Reader<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, at: usize) -> Reader<'a> {
        Reader { s: text.as_bytes(), i: at }
    }

    fn peek(&self) -> u8 {
        self.s.get(self.i).copied().unwrap_or(0)
    }

    fn rest(&self) -> &str {
        std::str::from_utf8(&self.s[self.i..(self.i + 60).min(self.s.len())]).unwrap_or("?")
    }

    fn skip(&mut self) {
        loop {
            while matches!(self.peek(), b' ' | b'\t' | b'\r' | b'\n') {
                self.i += 1;
            }
            if self.s[self.i..].starts_with(b"//") {
                while !matches!(self.peek(), b'\n' | 0) {
                    self.i += 1;
                }
            } else if self.s[self.i..].starts_with(b"/*") {
                let end = self.s[self.i..].windows(2).position(|w| w == b"*/").map_or(self.s.len(), |p| self.i + p + 2);
                self.i = end;
            } else {
                return;
            }
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        self.skip();
        if self.peek() != c {
            return Err(format!("expected '{}' at: {}", c as char, self.rest()));
        }
        self.i += 1;
        Ok(())
    }

    fn ident(&mut self) -> String {
        let start = self.i;
        while self.peek().is_ascii_alphanumeric() || matches!(self.peek(), b'_' | b'$') {
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.i]).into_owned()
    }

    fn string(&mut self) -> Result<String, String> {
        let q = self.peek();
        self.i += 1;
        let mut out = Vec::new();
        loop {
            match self.peek() {
                0 | b'\n' => return Err(format!("an unclosed string at: {}", self.rest())),
                b'\\' => {
                    self.i += 1;
                    out.push(self.peek());
                    self.i += 1;
                }
                c if c == q => {
                    self.i += 1;
                    return Ok(String::from_utf8_lossy(&out).into_owned());
                }
                c => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
    }

    fn object(&mut self) -> Result<Vec<Entry>, String> {
        self.expect(b'{')?;
        let mut out = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                b'}' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'.' if self.s[self.i..].starts_with(b"...") => {
                    self.i += 3;
                    out.push(Entry::Spread(self.ident()));
                }
                b'\'' | b'"' => {
                    let k = self.string()?;
                    self.expect(b':')?;
                    out.push(Entry::Pair(k, self.value()?));
                }
                c if c.is_ascii_alphanumeric() || c == b'_' || c == b'$' => {
                    let k = self.ident();
                    self.expect(b':')?;
                    out.push(Entry::Pair(k, self.value()?));
                }
                _ => return Err(format!("an object entry this reader can't read at: {}", self.rest())),
            }
            self.skip();
            if self.peek() == b',' {
                self.i += 1;
            }
        }
    }

    fn array(&mut self) -> Result<Vec<Json>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        loop {
            self.skip();
            if self.peek() == b']' {
                self.i += 1;
                return Ok(out);
            }
            match self.value()? {
                Value::Lit(j) => out.push(j),
                v => return Err(format!("an array item this reader can't read: {v:?}")),
            }
            self.skip();
            if self.peek() == b',' {
                self.i += 1;
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip();
        Ok(match self.peek() {
            b'\'' | b'"' => Value::Lit(Json::Str(self.string()?)),
            b'{' => Value::Obj(self.object()?),
            b'[' => Value::Lit(Json::Arr(self.array()?)),
            _ => {
                // A literal word or number, else an expression up to the entry's end.
                let start = self.i;
                let mut depth = 0i32;
                while self.i < self.s.len() {
                    match self.peek() {
                        b'(' | b'[' | b'{' => depth += 1,
                        b')' | b']' | b'}' if depth > 0 => depth -= 1,
                        b',' | b'}' | b']' | b'\n' if depth == 0 => break,
                        _ => {}
                    }
                    self.i += 1;
                }
                let text = String::from_utf8_lossy(&self.s[start..self.i]).trim().to_owned();
                match text.as_str() {
                    "true" => Value::Lit(Json::Bool(true)),
                    "false" => Value::Lit(Json::Bool(false)),
                    "null" => Value::Lit(Json::Null),
                    t => match t.parse::<f64>() {
                        Ok(n) if !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'e' | b'+')) => Value::Lit(Json::Num(n)),
                        _ => Value::Expr(text),
                    },
                }
            }
        })
    }
}

/// Line endings as LF.
fn source() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/settings.js");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// The object literal that follows `marker`.
fn object_after(text: &str, marker: &str) -> Result<Vec<Entry>, String> {
    let mut at = text.find(marker).ok_or_else(|| format!("settings.js: no `{marker}`"))?;
    // A function's object: the one its `return` gives.
    if marker.contains("function") {
        at += text[at..].find("return {").ok_or_else(|| format!("settings.js: no `return {{` in `{marker}`"))?;
    }
    let brace = text[at..].find('{').map(|p| at + p).ok_or_else(|| format!("settings.js: no object after `{marker}`"))?;
    Reader::new(text, brace).object().map_err(|e| format!("settings.js `{marker}`: {e}"))
}

fn array_after(text: &str, marker: &str) -> Result<Vec<Json>, String> {
    let at = text.find(marker).ok_or_else(|| format!("settings.js: no `{marker}`"))?;
    let open = text[at..].find('[').map(|p| at + p).ok_or_else(|| format!("settings.js: no array after `{marker}`"))?;
    Reader::new(text, open).array().map_err(|e| format!("settings.js `{marker}`: {e}"))
}

fn strings(v: &[Json]) -> Vec<String> {
    v.iter().map(|j| j.as_str().map_or_else(|| j.stringify(), str::to_owned)).collect()
}

/// Spreads resolved, `document.body.clientWidth > 600` = `wide`.
fn flatten(text: &str, entries: Vec<Entry>, wide: bool) -> Result<settings::Obj, String> {
    let mut out = settings::Obj::new();
    for e in entries {
        match e {
            Entry::Pair(k, Value::Lit(j)) => out.push((k, j)),
            Entry::Pair(k, Value::Obj(inner)) => {
                let inner = flatten(text, inner, wide)?;
                out.push((k, Json::Obj(inner)));
            }
            Entry::Pair(k, Value::Expr(x)) if x == "document.body.clientWidth > 600" => out.push((k, Json::Bool(wide))),
            Entry::Pair(k, Value::Expr(x)) => return Err(format!("settings.js: the value of `{k}` is `{x}`, which tests/drift.rs can't read: teach it")),
            Entry::Spread(name) if name == "HIGHLIGHT_DEFAULTS" => {
                // Computed from the two arrays (their values are the fixture's job); the arrays must be Rust's.
                let effects = strings(&array_after(text, "export const HIGHLIGHT_EFFECTS =")?);
                let categories = strings(&array_after(text, "export const HIGHLIGHT_CATEGORIES =")?);
                if effects != settings::HIGHLIGHT_EFFECTS || categories != settings::HIGHLIGHT_CATEGORIES {
                    return Err(format!("settings.js HIGHLIGHT_EFFECTS / CATEGORIES {effects:?} / {categories:?} differ from settings.rs's"));
                }
                out.extend(settings::highlight_defaults());
            }
            Entry::Spread(name) if name == "DEFAULT_COLORS" || name == "DEFAULT_SCHEME" => {
                let inner = object_after(text, &format!("export const {name} ="))?;
                out.extend(flatten(text, inner, wide)?);
            }
            Entry::Spread(name) => return Err(format!("settings.js spreads `...{name}`, which tests/drift.rs can't resolve: teach it")),
        }
    }
    Ok(out)
}

/// Every difference, named (empty: equal).
fn differences(what: &str, js: &settings::Obj, rust: &settings::Obj) -> Vec<String> {
    let mut out = Vec::new();
    for (k, v) in js {
        match rust.iter().find(|(r, _)| r == k) {
            None => out.push(format!("{what}: the page's `{k}` ({}) has no Rust counterpart: add it to crates/bsr-shell/src/settings.rs (the page's order), wire it in settings_apply.rs if it reaches the player, then run node tools/shell-fixtures.mjs", v.stringify())),
            Some((_, r)) if r != v => out.push(format!("{what}: `{k}` is {} in the page, {} in settings.rs", v.stringify(), r.stringify())),
            Some(_) => {}
        }
    }
    for (k, _) in rust {
        if !js.iter().any(|(j, _)| j == k) {
            out.push(format!("{what}: settings.rs has `{k}`, the page doesn't (removed there? then here too, and in REMOVED if stored values must go)"));
        }
    }
    if out.is_empty() {
        let (a, b): (Vec<&String>, Vec<&String>) = (js.iter().map(|(k, _)| k).collect(), rust.iter().map(|(k, _)| k).collect());
        if a != b {
            out.push(format!("{what}: the same keys in another order (the stored file must stay the page's text): page {a:?}"));
        }
    }
    out
}

fn check(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut run = |what: &str, r: Result<Vec<String>, String>| match r {
        Ok(d) => out.extend(d),
        Err(e) => out.push(format!("{what}: {e}")),
    };
    for wide in [true, false] {
        run(&format!("defaults() (wide {wide})"), object_after(text, "export function defaults()").and_then(|e| flatten(text, e, wide)).map(|js| differences("defaults()", &js, &settings::defaults(wide))));
    }
    run("GAME_SETTINGS", object_after(text, "export const GAME_SETTINGS =").and_then(|e| flatten(text, e, true)).map(|js| differences("GAME_SETTINGS", &js, &settings::game_settings())));
    let rust_units: settings::Obj = settings::UNITS.iter().map(|(k, u)| (k.to_string(), Json::str(u))).collect();
    run("UNITS", object_after(text, "const UNITS =").and_then(|e| flatten(text, e, true)).map(|js| differences("UNITS", &js, &rust_units)));
    let rust_unsupported: settings::Obj = settings::UNSUPPORTED.iter().map(|(k, u)| (k.to_string(), Json::str(u))).collect();
    run("UNSUPPORTED", object_after(text, "export const UNSUPPORTED =").and_then(|e| flatten(text, e, true)).map(|js| differences("UNSUPPORTED", &js, &rust_unsupported)));
    run(
        "REMOVED",
        array_after(text, "const REMOVED =").map(|js| {
            let js = strings(&js);
            if js == settings::REMOVED {
                Vec::new()
            } else {
                vec![format!("REMOVED: the page's {js:?}, settings.rs's {:?}", settings::REMOVED)]
            }
        }),
    );
    out
}

#[test]
fn page_settings_have_rust_counterparts() {
    let problems = check(&source());
    assert!(problems.is_empty(), "web/settings.js and crates/bsr-shell/src/settings.rs drifted apart:\n  {}", problems.join("\n  "));
}

/// A setting the page gains, a changed default, or an expression the reader can't read fails the guard, by name.
#[test]
fn the_guard_fails_loudly() {
    let text = source();
    let marker = "\t\tantiAliasing: '4',\n";
    let at = text.find("export function defaults()").unwrap();
    let pos = at + text[at..].find(marker).expect("defaults(): antiAliasing") + marker.len();
    let added = format!("{}\t\tbrandNewSetting: true,\n{}", &text[..pos], &text[pos..]);
    let problems = check(&added);
    assert!(problems.iter().any(|p| p.contains("`brandNewSetting`") && p.contains("no Rust counterpart")), "{problems:?}");
    let changed = text.replacen("\t\thitScoreItalics: true,", "\t\thitScoreItalics: false,", 1);
    assert!(check(&changed).iter().any(|p| p.contains("`hitScoreItalics` is false in the page")));
    let unread = format!("{}\t\tcomputed: Math.max(1, 2),\n{}", &text[..pos], &text[pos..]);
    assert!(check(&unread).iter().any(|p| p.contains("`computed`") && p.contains("can't read")));
    let removed = text.replacen("\t\tmainEffect: true,\n", "", 1);
    assert!(check(&removed).iter().any(|p| p.contains("settings.rs has `mainEffect`")));
}
