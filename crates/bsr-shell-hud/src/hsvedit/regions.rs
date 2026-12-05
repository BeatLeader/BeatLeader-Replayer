use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_max, js_min, js_round};

use super::js::{fixed_number, set, strict_equal, threshold, to_number};
use crate::hsv;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub index: usize,
    pub from: f64,
    pub to: f64,
}

pub fn regions(list: &[Json], max: f64) -> Vec<Region> {
    let integer = max.is_finite() && max.fract() == 0.0;
    (0..list.len())
        .rev()
        .map(|i| {
            let from = threshold(&list[i]);
            let to = if i > 0 {
                threshold(&list[i - 1])
            } else {
                js_max(max, from) + if integer { 1.0 } else { 1e-6 }
            };
            Region { index: i, from, to }
        })
        .collect()
}

pub fn region_at(list: &[Json], value: f64) -> Option<usize> {
    list.iter().position(|item| threshold(item) <= value)
}

/// `{...item}` copies: a non-object item becomes {}.
fn shallow(list: &[Json]) -> Vec<Json> {
    list.iter()
        .map(|item| {
            if matches!(item, Json::Obj(_)) {
                item.clone()
            } else {
                Json::Obj(Vec::new())
            }
        })
        .collect()
}

pub fn split_region(list: &[Json], index: usize, value: f64) -> Vec<Json> {
    let mut out = shallow(list);
    if value <= threshold(&out[index]) || (index > 0 && value >= threshold(&out[index - 1])) {
        return out;
    }
    let mut copy = out[index].clone();
    set(&mut copy, "threshold", Json::Num(value));
    if index == 0 && copy.get("fade").is_some_and(Json::truthy) {
        set(&mut copy, "fade", Json::Bool(false));
    }
    out.insert(index, copy);
    out
}

pub fn move_threshold(list: &[Json], index: usize, value: f64, step: f64) -> Vec<Json> {
    let mut out = shallow(list);
    let highest = if index > 0 {
        threshold(&out[index - 1]) - step
    } else {
        f64::INFINITY
    };
    let lowest = if index + 1 < out.len() {
        threshold(&out[index + 1]) + step
    } else {
        f64::NEG_INFINITY
    };
    let mut moved = js_min(highest, js_max(lowest, value));
    moved = if step >= 1.0 {
        js_round(moved)
    } else {
        js_round(moved / step) * step
    };
    let moved = if step >= 1.0 {
        moved
    } else {
        fixed_number(moved, 6)
    };
    set(&mut out[index], "threshold", Json::Num(moved));
    out
}

pub fn remove_region(list: &[Json], index: usize) -> Vec<Json> {
    let mut out = shallow(list);
    out.remove(index);
    if out
        .first()
        .and_then(|item| item.get("fade"))
        .is_some_and(Json::truthy)
    {
        set(&mut out[0], "fade", Json::Bool(false));
    }
    out
}

pub fn coverage(list: Option<&Json>, min: f64, required: bool) -> Option<String> {
    let list = list
        .and_then(Json::as_array)
        .filter(|list| !list.is_empty())?;
    let lowest = list[list.len() - 1].get("threshold");
    if to_number(lowest) <= min {
        return None;
    }
    let text = lowest.map_or_else(|| "undefined".to_owned(), Json::to_js_string);
    Some(if required {
        format!("Scores below {text} have no region: they show the plain number in white.")
    } else {
        format!("Below {text} no region applies: the part shows nothing.")
    })
}

pub fn color_at(list: &[Json], value: f64) -> Vec<f64> {
    let Some(i) = region_at(list, value) else {
        return vec![1.0, 1.0, 1.0];
    };
    let color = hsv::read_color(list[i].get("color"));
    if !list[i].get("fade").is_some_and(Json::truthy) || i == 0 {
        return color.to_vec();
    }
    let above = &list[i - 1];
    let above_color = hsv::read_color(above.get("color"));
    let t = if !strict_equal(above.get("threshold"), list[i].get("threshold")) {
        let x = (value - threshold(&list[i])) / (threshold(above) - threshold(&list[i]));
        if x.is_nan() {
            f64::NAN
        } else {
            x.clamp(0.0, 1.0)
        }
    } else {
        0.0
    };
    (0..4)
        .map(|k| color[k] + (above_color[k] - color[k]) * t)
        .collect()
}
