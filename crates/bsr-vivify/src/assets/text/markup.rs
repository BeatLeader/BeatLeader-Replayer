#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Style {
    pub(super) weight: i32,
    pub(super) italic: bool,
    pub(super) bold: bool,
    pub(super) color: [f32; 4],
}

fn named_color(s: &str) -> Option<[f32; 4]> {
    Some(match s {
        "red" => [1.0, 0.0, 0.0, 1.0],
        "white" => [1.0, 1.0, 1.0, 1.0],
        "black" => [0.0, 0.0, 0.0, 1.0],
        "green" => [0.0, 1.0, 0.0, 1.0],
        "blue" => [0.0, 0.0, 1.0, 1.0],
        "yellow" => [1.0, 0.92, 0.016, 1.0],
        "orange" => [1.0, 0.5, 0.0, 1.0],
        "purple" => [0.63, 0.13, 0.94, 1.0],
        _ => {
            let h = s.strip_prefix('#')?;
            let p = |i: usize| {
                u8::from_str_radix(h.get(i..i + 2)?, 16)
                    .ok()
                    .map(|x| x as f32 / 255.0)
            };
            match h.len() {
                6 => [p(0)?, p(2)?, p(4)?, 1.0],
                8 => [p(0)?, p(2)?, p(4)?, p(6)?],
                _ => return None,
            }
        }
    })
}

/// TMP: an unknown or malformed tag ("< AETHER >") stays text.
pub(super) fn rich(text: &str, base: Style, enabled: bool) -> Vec<(char, Style)> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, Style)> = Vec::new();
    let mut st = base;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if enabled && c == '<' {
            if let Some(len) = chars[i + 1..].iter().position(|&x| x == '>') {
                let tag: String = chars[i + 1..i + 1 + len].iter().collect();
                let t = tag.trim();
                let (name, value) = match t.find('=') {
                    Some(k) => (
                        t[..k].trim().to_ascii_lowercase(),
                        Some(t[k + 1..].trim().trim_matches('"').to_string()),
                    ),
                    None => (t.to_ascii_lowercase(), None),
                };
                // a tag's name follows '<' without a space
                let applied = !tag.starts_with(' ')
                    && match (name.as_str(), value) {
                        ("font-weight", Some(v)) => v
                            .parse::<i32>()
                            .map(|w| {
                                stack.push(("font-weight".into(), st));
                                st.weight = w;
                            })
                            .is_ok(),
                        ("color", Some(v)) => named_color(&v.to_ascii_lowercase())
                            .map(|c| {
                                stack.push(("color".into(), st));
                                st.color = c;
                            })
                            .is_some(),
                        ("i", None) => {
                            stack.push(("i".into(), st));
                            st.italic = true;
                            true
                        }
                        ("b", None) => {
                            stack.push(("b".into(), st));
                            st.bold = true;
                            true
                        }
                        ("br", None) => {
                            out.push(('\n', st));
                            true
                        }
                        (n, None) if n.starts_with('/') => {
                            let n = &n[1..];
                            match stack.iter().rposition(|(k, _)| k == n) {
                                Some(p) => {
                                    st = stack[p].1;
                                    stack.truncate(p);
                                    true
                                }
                                None => false,
                            }
                        }
                        _ => false,
                    };
                if applied {
                    i += len + 2;
                    continue;
                }
            }
        }
        out.push((c, st));
        i += 1;
    }
    out
}
