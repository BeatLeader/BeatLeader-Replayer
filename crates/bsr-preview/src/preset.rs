use bsr_format::zip::{crc32_update, read_zip, read_zip_entry};

/// Models/RootType.cs, by ordinal.
pub const ROOT_NAMES: [&str; 14] = [
    "Saber",
    "Controller",
    "Platform",
    "Headset",
    "MenuPointer",
    "MenuLaser",
    "MenuCursor",
    "NoteBody",
    "NoteArrow",
    "NoteDot",
    "ChainHeadBody",
    "ChainLink",
    "Bomb",
    "ChainTail",
];

pub const SABER: i64 = 0;
pub const CONTROLLER: i64 = 1;
pub const PLATFORM: i64 = 2;
pub const HEADSET: i64 = 3;
pub const MENU_POINTER: i64 = 4;
pub const MENU_LASER: i64 = 5;
pub const MENU_CURSOR: i64 = 6;
pub const NOTE_BODY: i64 = 7;
pub const NOTE_ARROW: i64 = 8;
pub const NOTE_DOT: i64 = 9;
pub const CHAIN_HEAD_BODY: i64 = 10;
pub const CHAIN_LINK: i64 = 11;
pub const BOMB: i64 = 12;
pub const CHAIN_TAIL: i64 = 13;

pub struct PresetFile {
    pub bytes: Vec<u8>,
    pub main: i64,
    pub filled: Vec<i64>,
}

const PRESET_JSON: &str = "preset.json";
const JSON_LIMIT: usize = 64 << 20;

pub fn read(bytes: Vec<u8>) -> Result<PresetFile, String> {
    let json = preset_json(&bytes)?;
    let text = std::str::from_utf8(&json).map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let member = |o: &serde_json::Value, key: &str| {
        o.as_object().and_then(|m| {
            m.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v.clone())
        })
    };
    let main = member(&v, "RootSettings")
        .and_then(|r| member(&r, "Type"))
        .map_or(Ok(SABER), |t| root_type(&t))?;
    let has_modules = |o: &serde_json::Value| {
        member(o, "Modules")
            .and_then(|m| m.as_array().map(|a| !a.is_empty()))
            .unwrap_or(false)
    };
    let filled = match member(&v, "Roots").and_then(|r| r.as_array().cloned()) {
        Some(roots) => roots
            .iter()
            .filter(|r| has_modules(r))
            .filter_map(|r| member(r, "Type").and_then(|t| root_type(&t).ok()))
            .collect(),
        None if has_modules(&v) => vec![main],
        None => Vec::new(),
    };
    Ok(PresetFile {
        bytes,
        main,
        filled,
    })
}

/// A Type value: the ordinal, or the name (Newtonsoft's StringEnumConverter), case aside.
fn root_type(v: &serde_json::Value) -> Result<i64, String> {
    let n = match v {
        serde_json::Value::Number(n) => n.as_i64(),
        serde_json::Value::String(s) => ROOT_NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(s.trim()))
            .map(|i| i as i64),
        _ => None,
    };
    n.filter(|n| (0..ROOT_NAMES.len() as i64).contains(n))
        .ok_or_else(|| format!("{PRESET_JSON}: unknown root type {v}"))
}

pub fn root_name(t: i64) -> &'static str {
    usize::try_from(t)
        .ok()
        .and_then(|i| ROOT_NAMES.get(i))
        .copied()
        .unwrap_or("?")
}

fn preset_json(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.starts_with(b"PK") {
        Ok(read_zip_entry(bytes, PRESET_JSON, JSON_LIMIT)
            .map_err(|e| format!("preset: {e}"))?
            .ok_or(format!("preset: no {PRESET_JSON}"))?
            .data)
    } else {
        Ok(bytes.to_vec())
    }
}

pub fn on_saber_anchor(file: &PresetFile) -> Result<Vec<u8>, String> {
    let edit = |json: &[u8]| retarget(json, file.main);
    if !file.bytes.starts_with(b"PK") {
        return edit(&file.bytes);
    }
    let mut entries = read_zip(&file.bytes).map_err(|e| format!("preset: {e}"))?;
    let entry = entries
        .iter_mut()
        .find(|e| e.name == PRESET_JSON)
        .ok_or(format!("preset: no {PRESET_JSON}"))?;
    entry.data = edit(&entry.data)?;
    Ok(stored_zip(
        entries.iter().map(|e| (e.name.as_str(), e.data.as_slice())),
    ))
}

fn retarget(json: &[u8], main: i64) -> Result<Vec<u8>, String> {
    let start = if json.starts_with("\u{feff}".as_bytes()) {
        3
    } else {
        0
    };
    let doc = Scan { s: json, i: start }
        .document()
        .map_err(|e| format!("{PRESET_JSON}: {e}"))?;
    let mut spans = Vec::new();
    if let Some(t) = doc.member("RootSettings").and_then(|r| r.member("Type")) {
        spans.push(t.span.clone());
    }
    if let Some(Node::Array(roots)) = doc.member("Roots").map(|r| &r.node) {
        for t in roots.iter().filter_map(|r| r.member("Type")) {
            let text = std::str::from_utf8(&json[t.span.clone()]).unwrap_or("");
            if serde_json::from_str(text)
                .ok()
                .and_then(|v| root_type(&v).ok())
                == Some(main)
            {
                spans.push(t.span.clone());
            }
        }
    }
    spans.sort_by_key(|s| s.start);
    let mut out = Vec::with_capacity(json.len());
    let mut at = 0;
    for s in spans {
        out.extend_from_slice(&json[at..s.start]);
        out.push(b'0');
        at = s.end;
    }
    out.extend_from_slice(&json[at..]);
    Ok(out)
}

fn stored_zip<'a>(entries: impl Iterator<Item = (&'a str, &'a [u8])>) -> Vec<u8> {
    const UTF8: u16 = 1 << 11;
    const DATE_1980: u16 = (1 << 5) | 1;
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut count = 0u16;
    for (name, data) in entries {
        let crc = crc32_update(0, data);
        let offset = out.len() as u32;
        let size = data.len() as u32;
        let common = |b: &mut Vec<u8>| {
            for v in [20u16, UTF8, 0, 0, DATE_1980] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            for v in [crc, size, size] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            b.extend_from_slice(&(name.len() as u16).to_le_bytes());
            b.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central);
        for v in [0u16, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        count += 1;
    }
    let central_at = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

struct Spanned {
    span: std::ops::Range<usize>,
    node: Node,
}

enum Node {
    Object(Vec<(String, Spanned)>),
    Array(Vec<Spanned>),
    Scalar,
}

impl Spanned {
    /// Newtonsoft matches member names regardless of case.
    fn member(&self, key: &str) -> Option<&Spanned> {
        match &self.node {
            Node::Object(m) => m
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Scan<'a> {
    s: &'a [u8],
    i: usize,
}

impl Scan<'_> {
    fn document(mut self) -> Result<Spanned, String> {
        let v = self.value(0)?;
        self.ws();
        if self.i != self.s.len() {
            return Err(format!("trailing bytes at {}", self.i));
        }
        Ok(v)
    }

    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        self.ws();
        if self.peek() != Some(c) {
            return Err(format!("expected '{}' at {}", c as char, self.i));
        }
        self.i += 1;
        Ok(())
    }

    fn value(&mut self, depth: u32) -> Result<Spanned, String> {
        if depth > 256 {
            return Err("nested too deep".into());
        }
        self.ws();
        let start = self.i;
        let node = match self.peek() {
            Some(b'{') => {
                self.i += 1;
                let mut members = Vec::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                } else {
                    loop {
                        self.ws();
                        let k = self.string()?;
                        let key =
                            String::from_utf8_lossy(&self.s[k.start + 1..k.end - 1]).into_owned();
                        self.expect(b':')?;
                        members.push((key, self.value(depth + 1)?));
                        self.ws();
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("expected ',' or '}}' at {}", self.i)),
                        }
                    }
                }
                Node::Object(members)
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                } else {
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.ws();
                        match self.peek() {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                break;
                            }
                            _ => return Err(format!("expected ',' or ']' at {}", self.i)),
                        }
                    }
                }
                Node::Array(items)
            }
            Some(b'"') => {
                self.string()?;
                Node::Scalar
            }
            Some(_) => {
                while self.i < self.s.len()
                    && !matches!(
                        self.s[self.i],
                        b',' | b']' | b'}' | b' ' | b'\t' | b'\n' | b'\r'
                    )
                {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("expected a value at {start}"));
                }
                Node::Scalar
            }
            None => return Err("unexpected end".into()),
        };
        Ok(Spanned {
            span: start..self.i,
            node,
        })
    }

    fn string(&mut self) -> Result<std::ops::Range<usize>, String> {
        let start = self.i;
        if self.peek() != Some(b'"') {
            return Err(format!("expected a string at {start}"));
        }
        self.i += 1;
        while let Some(c) = self.peek() {
            self.i += 1;
            match c {
                b'\\' => self.i += 1,
                b'"' => return Ok(start..self.i),
                _ => {}
            }
        }
        Err("unterminated string".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_keeps_the_rest_as_written() {
        let json = br#"{"Version": 2, "RootSettings": {"Description": "x", "Type": "MenuLaser"}, "Roots": [{"Type": 5, "Modules": [{"$type": "a", "Type": 5}]}, {"Type": 4, "Modules": []}]}"#;
        let out = retarget(json, MENU_LASER).unwrap();
        assert_eq!(
            std::str::from_utf8(&out).unwrap(),
            r#"{"Version": 2, "RootSettings": {"Description": "x", "Type": 0}, "Roots": [{"Type": 0, "Modules": [{"$type": "a", "Type": 5}]}, {"Type": 4, "Modules": []}]}"#
        );
        let file = read(out).unwrap();
        assert_eq!((file.main, file.filled), (SABER, vec![SABER]));
    }

    #[test]
    fn stored_zip_reads_back() {
        let zip = stored_zip(
            [
                ("preset.json", &b"{}"[..]),
                ("geometry/a.glb", &[1u8, 2, 3][..]),
            ]
            .into_iter(),
        );
        let entries = read_zip(&zip).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|e| e.crc_ok));
        assert_eq!(
            (entries[1].name.as_str(), entries[1].data.as_slice()),
            ("geometry/a.glb", &[1u8, 2, 3][..])
        );
    }

    #[test]
    fn version_one_fills_its_main_root() {
        let file = read(br#"{"Version": 1, "RootSettings": {"Type": 6}, "Modules": [{"ModuleId": "reezonate.blur-saber"}]}"#.to_vec()).unwrap();
        assert_eq!((file.main, file.filled), (MENU_CURSOR, vec![MENU_CURSOR]));
        let none = read(br#"{"Modules": []}"#.to_vec()).unwrap();
        assert_eq!((none.main, none.filled.len()), (SABER, 0));
    }
}
