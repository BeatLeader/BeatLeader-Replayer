use std::cmp::Ordering;

use bsr_shell_core::json::{obj_remove, obj_set, Json};
use bsr_shell_core::number::js_number;

use super::js::{list_mut, set, strict_equal, threshold, to_number, white_region};
use super::lists::LISTS;

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    CreateList(&'static str),
    AddRegion(&'static str),
    Merge(&'static str),
    Sort(&'static str),
    StopFade(&'static str),
    Precision,
    Offset,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub list: &'static str,
    pub message: String,
    pub label: &'static str,
    pub fix: Fix,
}

pub fn explain(json: &Json) -> Vec<Problem> {
    let mut out = Vec::new();
    for spec in &LISTS {
        let (key, name) = (spec.key, spec.title);
        // The colored lists are the judgment lists, which HSV requires.
        let required = spec.colored;
        let none = || format!("{name}: there are none; a config needs at least one.");
        let Some(list) = json.get(key).and_then(Json::as_array) else {
            if required {
                out.push(Problem {
                    list: key,
                    message: none(),
                    label: "Add one",
                    fix: Fix::CreateList(key),
                });
            }
            continue;
        };
        if required && list.is_empty() {
            out.push(Problem {
                list: key,
                message: none(),
                label: "Add one",
                fix: Fix::AddRegion(key),
            });
            continue;
        }
        let thresholds: Vec<f64> = list
            .iter()
            .map(|item| {
                let n = threshold(item);
                if n.is_nan() || n == 0.0 {
                    0.0
                } else {
                    n
                }
            })
            .collect();
        let sorted = thresholds.windows(2).all(|pair| pair[0] > pair[1]);
        let duplicate = thresholds
            .iter()
            .enumerate()
            .find(|(i, t)| thresholds.iter().position(|other| other == *t) != Some(*i))
            .map(|(_, t)| *t);
        if let Some(duplicate) = duplicate {
            out.push(Problem {
                list: key,
                message: format!(
                    "{name}: two regions start at {}. Each region needs its own starting value.",
                    js_number(duplicate)
                ),
                label: "Merge them",
                fix: Fix::Merge(key),
            });
        } else if !sorted {
            out.push(Problem {
                list: key,
                message: format!(
                    "{name}: the regions are out of order (HSV wants the highest first)."
                ),
                label: "Sort them",
                fix: Fix::Sort(key),
            });
        }
        let top_fades = list
            .first()
            .filter(|top| top.truthy())
            .and_then(|top| top.get("fade"))
            .is_some_and(Json::truthy);
        if required && top_fades {
            out.push(Problem {
                list: key,
                message: format!(
                    "{name}: the top region fades, but nothing is above it to fade into."
                ),
                label: "Stop its fade",
                fix: Fix::StopFade(key),
            });
        }
    }
    if let Some(precision) = json.get("timeDependenceDecimalPrecision") {
        let n = to_number(Some(precision));
        if n < 0.0 || n > 99.0 {
            out.push(Problem {
                list: "timing",
                message: "Time dependency decimals must be 0 to 99.".into(),
                label: "Use 1",
                fix: Fix::Precision,
            });
        }
    }
    if let Some(offset) = json.get("timeDependenceDecimalOffset") {
        let n = to_number(Some(offset));
        if n < 0.0 || n > 38.0 {
            out.push(Problem {
                list: "timing",
                message: "The time dependency scale must be 10^0 to 10^38.".into(),
                label: "Use ×100",
                fix: Fix::Offset,
            });
        }
    }
    out
}

pub fn apply_fix(json: &mut Json, fix: &Fix) {
    match fix {
        Fix::CreateList(key) => set(json, key, Json::Arr(vec![white_region()])),
        Fix::AddRegion(key) => {
            if let Some(list) = list_mut(json, key) {
                list.push(white_region());
            }
        }
        Fix::Merge(key) => {
            if let Some(list) = list_mut(json, key) {
                let all = list.clone();
                let mut k = 0;
                list.retain(|item| {
                    let first = all.iter().position(|other| {
                        strict_equal(other.get("threshold"), item.get("threshold"))
                    }) == Some(k);
                    k += 1;
                    first
                });
            }
        }
        Fix::Sort(key) => {
            if let Some(list) = list_mut(json, key) {
                // The page's comparator: NaN compares equal.
                list.sort_by(|a, b| {
                    (threshold(b) - threshold(a))
                        .partial_cmp(&0.0)
                        .unwrap_or(Ordering::Equal)
                });
            }
        }
        Fix::StopFade(key) => {
            if let Some(top) = list_mut(json, key).and_then(|list| list.first_mut()) {
                set(top, "fade", Json::Bool(false));
            }
        }
        Fix::Precision => set(json, "timeDependenceDecimalPrecision", Json::Num(1.0)),
        Fix::Offset => set(json, "timeDependenceDecimalOffset", Json::Num(2.0)),
    }
}

const KEYS: [&str; 25] = [
    "majorVersion",
    "minorVersion",
    "patchVersion",
    "displayMode",
    "useFixedPos",
    "fixedPosX",
    "fixedPosY",
    "fixedPosZ",
    "fixedPosition",
    "targetPositionOffset",
    "doIntermediateUpdates",
    "assumeMaxPostSwing",
    "judgments",
    "chainHeadJudgments",
    "chainLinkDisplay",
    "beforeCutAngleJudgments",
    "accuracyJudgments",
    "afterCutAngleJudgments",
    "timeDependenceDecimalPrecision",
    "timeDependenceDecimalOffset",
    "timeDependenceJudgments",
    "randomizeBadCutDisplays",
    "badCutDisplays",
    "randomizeMissDisplays",
    "missDisplays",
];
const ITEM_KEYS: [&str; 8] = ["threshold", "text", "color", "fade", "type", "x", "y", "z"];
const LIST_KEYS: [&str; 8] = [
    "judgments",
    "chainHeadJudgments",
    "beforeCutAngleJudgments",
    "accuracyJudgments",
    "afterCutAngleJudgments",
    "timeDependenceJudgments",
    "badCutDisplays",
    "missDisplays",
];
const OBJECT_KEYS: [&str; 3] = ["chainLinkDisplay", "fixedPosition", "targetPositionOffset"];

fn rename_keys(object: &mut Json, names: &[&str]) -> usize {
    let Json::Obj(entries) = object else {
        return 0;
    };
    let mut renamed = 0;
    for name in names {
        if entries.iter().any(|(key, _)| key == name) {
            continue;
        }
        let lower = name.to_lowercase();
        let Some(key) = entries
            .iter()
            .find(|(key, _)| key.to_lowercase() == lower)
            .map(|(key, _)| key.clone())
        else {
            continue;
        };
        let value = obj_remove(entries, &key).unwrap_or(Json::Null);
        // The page's obj[name] = obj[key] adds the name last.
        obj_set(entries, name, value);
        renamed += 1;
    }
    renamed
}

pub fn canonical_keys(json: &mut Json) -> usize {
    let mut renamed = rename_keys(json, &KEYS);
    let Json::Obj(entries) = json else {
        return renamed;
    };
    for (key, value) in entries.iter_mut() {
        if LIST_KEYS.contains(&key.as_str()) {
            if let Json::Arr(items) = value {
                for item in items {
                    renamed += rename_keys(item, &ITEM_KEYS);
                }
            }
        } else if OBJECT_KEYS.contains(&key.as_str()) {
            renamed += rename_keys(value, &ITEM_KEYS);
        }
    }
    renamed
}
