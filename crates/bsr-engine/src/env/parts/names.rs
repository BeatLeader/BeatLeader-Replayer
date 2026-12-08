use super::*;

pub(super) fn tagged(v: &Value) -> bool {
    !v.is_null() && *v != Value::Bool(false)
}

pub(super) fn is_generic(s: &str) -> bool {
    GENERIC.contains(&s.to_lowercase().as_str())
}

pub(super) fn lower_at(c: &[char], i: usize) -> bool {
    c.get(i).is_some_and(|c| c.is_ascii_lowercase())
}

/// "NearBuildingLeft (2)" -> "NearBuilding", "RearPillarAL" -> "RearPillar", "LeftRail" -> "Rail".
pub fn stem(name: &str) -> String {
    let mut s = name.trim().to_string();
    loop {
        let before = s.clone();
        for suffix in [" (Clone)", "(Clone)"] {
            if let Some(t) = s.strip_suffix(suffix) {
                s = t.trim_end().to_string();
            }
        }
        // " (12)"
        if s.ends_with(')') {
            if let Some(open) = s.rfind('(') {
                let inner = &s[open + 1..s.len() - 1];
                if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                    s = s[..open].trim_end().to_string();
                }
            }
        }
        let t = s.trim_end_matches(|c: char| c.is_ascii_digit());
        if t.len() != s.len() && !t.is_empty() {
            s = t.trim_end_matches([' ', '_']).to_string();
        }
        let c: Vec<char> = s.chars().collect();
        let n = c.len();
        // ...Left / ...Right / ...L / ...R after a lowercase letter or digit
        let mut cut = None;
        for w in ["Left", "Right", "L", "R"] {
            let wl = w.len();
            if n > wl
                && s.ends_with(w)
                && (lower_at(&c, n - wl - 1) || c[n - wl - 1].is_ascii_digit())
            {
                cut = Some(n - wl);
                break;
            }
        }
        // ...AL / ...BR (a variant letter and a side) after a lowercase letter
        if cut.is_none()
            && n >= 3
            && (c[n - 1] == 'L' || c[n - 1] == 'R')
            && c[n - 2].is_ascii_uppercase()
            && lower_at(&c, n - 3)
        {
            cut = Some(n - 2);
        }
        // ..._L / ... Left after a separator
        if cut.is_none() {
            for w in ["Left", "Right", "L", "R"] {
                let wl = w.len();
                if n > wl + 1 && s.ends_with(w) && (c[n - wl - 1] == ' ' || c[n - wl - 1] == '_') {
                    let mut k = n - wl;
                    while k > 0 && (c[k - 1] == ' ' || c[k - 1] == '_') {
                        k -= 1;
                    }
                    if k > 0 && c[k - 1].is_ascii_alphanumeric() {
                        cut = Some(k);
                    }
                    break;
                }
            }
        }
        // a variant letter A-D after a lowercase letter ("RearPillarA")
        if cut.is_none() && n >= 2 && ('A'..='D').contains(&c[n - 1]) {
            let mut k = n - 1;
            while k > 0 && (c[k - 1] == ' ' || c[k - 1] == '_') {
                k -= 1;
            }
            if k > 0 && lower_at(&c, k - 1) {
                cut = Some(k);
            }
        }
        if let Some(k) = cut {
            s = c[..k].iter().collect();
        }
        // "DragonsSidePSL" -> "DragonsSide", "StarSkyPS" -> "StarSky"
        for ps in ["PSL", "PSR", "PS"] {
            if let Some(t) = s.strip_suffix(ps) {
                if t.chars().last().is_some_and(|c| c.is_ascii_lowercase()) {
                    s = t.to_string();
                    break;
                }
            }
        }
        for v in ["TPVariant", "ReflProbeVariant", "Variant"] {
            if let Some(t) = s.strip_suffix(v) {
                if !t.is_empty() {
                    s = t.to_string();
                }
                break;
            }
        }
        for w in ["Left", "Right"] {
            if let Some(t) = s.strip_prefix(w) {
                if t.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                    s = t.to_string();
                }
            }
        }
        s = s.trim_end_matches([' ', '_']).to_string();
        if s == before {
            break;
        }
    }
    if s == "Static Batch Component Container" || s == "Static" {
        return "Construction".into();
    }
    if s.is_empty() {
        name.trim().to_string()
    } else {
        s
    }
}

/// "BGConstructions" -> "Background constructions", "Cube2dFront" -> "Cube 2D front".
pub fn pretty(s: &str) -> String {
    let s = s
        .replace("TrackLaneRings", "Rings")
        .replace("TrackLaneRing", "Ring")
        .replace('_', " ");
    let c: Vec<char> = s.chars().collect();
    let mut spaced = String::new();
    for i in 0..c.len() {
        if i > 0 && c[i].is_ascii_uppercase() {
            let prev = c[i - 1];
            let next_lower = c.get(i + 1).is_some_and(|x| x.is_ascii_lowercase());
            if prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_lower)
            {
                spaced.push(' ');
            }
        }
        spaced.push(c[i]);
    }
    let words: Vec<String> = spaced
        .split_whitespace()
        .enumerate()
        .map(|(i, w)| {
            if w == "BG" {
                "background".to_string()
            } else if i == 0 || (w.len() > 1 && w.chars().all(|c| !c.is_ascii_lowercase())) {
                w.to_string()
            } else {
                w.to_lowercase()
            }
        })
        .collect();
    let mut words: Vec<String> = words
        .into_iter()
        .flat_map(|w| match w.strip_suffix("2d") {
            Some(p) if !p.is_empty() => vec![p.to_string(), "2D".to_string()],
            _ => vec![w],
        })
        .collect();
    while words.len() > 1
        && words
            .last()
            .is_some_and(|w| w == "wrapper" || w == "global")
    {
        words.pop();
    }
    let t = words.join(" ");
    let mut out = String::new();
    for (i, ch) in t.chars().enumerate() {
        if i == 0 {
            out.extend(ch.to_uppercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Floor / Floors are one part.
pub fn norm(name: &str) -> String {
    let mut k = String::new();
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            k.push(ch);
        } else if !k.is_empty() && !k.ends_with('-') {
            k.push('-');
        }
    }
    let k = k.trim_end_matches('-').to_string();
    if k.len() > 3 && k.ends_with('s') {
        k[..k.len() - 1].to_string()
    } else {
        k
    }
}
