use bsr_shell_core::json::{obj_remove, obj_set, Json};
use bsr_shell_hud::hsvedit as e;
use egui::Color32;

pub(super) fn list_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Vec<Json>> {
    match json {
        Json::Obj(o) => o.iter_mut().find(|(k, _)| k == key).and_then(|(_, v)| {
            if let Json::Arr(a) = v {
                Some(a)
            } else {
                None
            }
        }),
        _ => None,
    }
}

pub(super) fn child_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Json> {
    match json {
        Json::Obj(o) => o.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v),
        _ => None,
    }
}

pub(super) fn set(json: &mut Json, key: &str, v: Json) {
    if let Json::Obj(o) = json {
        obj_set(o, key, v);
    }
}

pub(super) fn remove(json: &mut Json, key: &str) {
    if let Json::Obj(o) = json {
        obj_remove(o, key);
    }
}

pub(super) fn text_of(item: &Json) -> String {
    item.get("text")
        .filter(|t| !matches!(t, Json::Null))
        .map_or_else(String::new, Json::to_js_string)
}

pub(super) fn rgb_bytes(c: [f64; 4]) -> [u8; 3] {
    [0, 1, 2].map(|i| (c[i].clamp(0.0, 1.0) * 255.0).round() as u8)
}

pub(super) fn css(c: &[f64]) -> Color32 {
    let b = |i: usize| (c.get(i).copied().unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(b(0), b(1), b(2))
}

pub(super) fn write_color(item: &mut Json, rgb: [u8; 3]) {
    let fourth = item
        .get("color")
        .and_then(Json::as_array)
        .filter(|a| a.len() > 3)
        .map_or(Json::Num(1.0), |a| a[3].clone());
    let hex = format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
    let c = e::from_hex(&hex);
    set(
        item,
        "color",
        Json::Arr(vec![
            Json::Num(c[0]),
            Json::Num(c[1]),
            Json::Num(c[2]),
            fourth,
        ]),
    );
}

pub(super) fn opaque(c: [f64; 4]) -> [f64; 4] {
    [c[0], c[1], c[2], 1.0]
}
