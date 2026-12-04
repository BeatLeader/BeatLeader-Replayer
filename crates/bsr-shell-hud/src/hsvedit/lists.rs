use std::cmp::Ordering;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::{js_number, js_round, js_to_fixed};

use super::js::{fixed_number, js_max, js_min, threshold, white};
use super::regions::regions;
use crate::hsv::Gameplay;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutValue {
    Total,
    Before,
    Center,
    After,
    TimeDependence,
}

#[derive(Clone, Copy, Debug)]
pub struct ListSpec {
    pub key: &'static str,
    pub title: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub colored: bool,
    pub value: CutValue,
    pub cuts: &'static [Gameplay],
    pub gameplay: Gameplay,
    pub token: Option<&'static str>,
    pub time_dependence: bool,
    pub hint: &'static str,
}

pub const LISTS: [ListSpec; 6] = [
    ListSpec {
        key: "judgments",
        title: "Score regions",
        min: 0.0,
        max: 115.0,
        step: 1.0,
        colored: true,
        value: CutValue::Total,
        cuts: &[Gameplay::Normal],
        gameplay: Gameplay::Normal,
        token: None,
        time_dependence: false,
        hint: "The cut score of notes (0-115)",
    },
    ListSpec {
        key: "chainHeadJudgments",
        title: "Chain head regions",
        min: 0.0,
        max: 85.0,
        step: 1.0,
        colored: true,
        value: CutValue::Total,
        cuts: &[Gameplay::ChainHead],
        gameplay: Gameplay::ChainHead,
        token: None,
        time_dependence: false,
        hint: "The cut score of chain heads (0-85: no after-cut part)",
    },
    ListSpec {
        key: "beforeCutAngleJudgments",
        title: "Before-cut regions",
        min: 0.0,
        max: 70.0,
        step: 1.0,
        colored: false,
        value: CutValue::Before,
        cuts: &[Gameplay::Normal, Gameplay::ChainHead],
        gameplay: Gameplay::Normal,
        token: Some("B"),
        time_dependence: false,
        hint: "What the “before-cut judgment” part shows, by the before-cut points (0-70)",
    },
    ListSpec {
        key: "accuracyJudgments",
        title: "Center regions",
        min: 0.0,
        max: 15.0,
        step: 1.0,
        colored: false,
        value: CutValue::Center,
        cuts: &[Gameplay::Normal, Gameplay::ChainHead],
        gameplay: Gameplay::Normal,
        token: Some("C"),
        time_dependence: false,
        hint: "What the “center judgment” part shows, by the center points (0-15)",
    },
    ListSpec {
        key: "afterCutAngleJudgments",
        title: "After-cut regions",
        min: 0.0,
        max: 30.0,
        step: 1.0,
        colored: false,
        value: CutValue::After,
        cuts: &[Gameplay::Normal],
        gameplay: Gameplay::Normal,
        token: Some("A"),
        time_dependence: false,
        hint: "What the “after-cut judgment” part shows, by the after-cut points (0-30)",
    },
    ListSpec {
        key: "timeDependenceJudgments",
        title: "Time dependency regions",
        min: 0.0,
        max: 1.0,
        step: 0.01,
        colored: false,
        value: CutValue::TimeDependence,
        cuts: &[Gameplay::Normal, Gameplay::ChainHead],
        gameplay: Gameplay::Normal,
        token: Some("T"),
        time_dependence: true,
        hint: "What the “time dependency judgment” part shows: 0 = the cut’s timing did not matter, 1 = it mattered most",
    },
];

pub fn list_spec(key: &str) -> &'static ListSpec {
    LISTS
        .iter()
        .find(|list| list.key == key)
        .unwrap_or(&LISTS[0])
}

#[derive(Clone, Debug, PartialEq)]
pub struct RegionNumbers {
    pub middle: f64,
    pub can_split: bool,
    pub upper: String,
}

impl ListSpec {
    pub fn format_value(&self, value: f64) -> String {
        if self.step >= 1.0 {
            js_number(js_round(value))
        } else {
            js_to_fixed(value, 2)
        }
    }

    pub fn new_region(&self) -> Json {
        let mut region = vec![
            ("threshold".into(), Json::Num(self.min)),
            (
                "text".into(),
                Json::str(if self.colored { "%s" } else { "" }),
            ),
        ];
        if self.colored {
            region.push(("color".into(), white()));
            region.push(("fade".into(), Json::Bool(false)));
        }
        Json::Obj(region)
    }

    pub fn region_numbers(&self, list: &[Json], i: usize) -> RegionNumbers {
        let Some(region) = regions(list, self.max)
            .into_iter()
            .find(|region| region.index == i)
        else {
            return RegionNumbers {
                middle: f64::NAN,
                can_split: false,
                upper: String::new(),
            };
        };
        let whole = self.step >= 1.0;
        let top = if whole {
            js_min(region.to, self.max + 1.0)
        } else {
            js_min(region.to, self.max)
        };
        let middle = if whole {
            ((region.from + top) / 2.0).floor()
        } else {
            fixed_number(
                js_round((region.from + top) / 2.0 / self.step) * self.step,
                6,
            )
        };
        let upper = match i {
            0 => "and up".into(),
            _ if whole => format!("to {}", self.format_value(threshold(&list[i - 1]) - 1.0)),
            _ => format!("to below {}", self.format_value(threshold(&list[i - 1]))),
        };
        RegionNumbers {
            middle,
            can_split: middle > region.from && middle < region.to,
            upper,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub cells: f64,
    pub zoomed: bool,
    pub zoomable: bool,
}

impl View {
    pub fn cell_value(&self, k: f64) -> f64 {
        if self.step >= 1.0 {
            self.min + k
        } else {
            fixed_number(self.min + k * self.step, 6)
        }
    }
}

pub fn view_of(spec: &ListSpec, list: &[Json], values: Option<&[f64]>, zoom: bool) -> View {
    let view = |min: f64, zoomable: bool| View {
        min,
        max: spec.max,
        step: spec.step,
        cells: js_round((spec.max - min) / spec.step) + 1.0,
        zoomed: min > spec.min,
        zoomable,
    };
    let low = match values.filter(|values| values.len() >= 10) {
        Some(values) => {
            let mut sorted = values.to_vec();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
            sorted[(sorted.len() as f64 * 0.03).floor() as usize]
        }
        None => {
            let thresholds: Vec<f64> = list[..list.len().saturating_sub(1)]
                .iter()
                .map(threshold)
                .filter(|threshold| *threshold > spec.min && *threshold <= spec.max)
                .collect();
            if thresholds.is_empty() {
                spec.min
            } else {
                thresholds.iter().copied().fold(f64::INFINITY, js_min)
            }
        }
    };
    let span = spec.max - spec.min;
    let mut zoomed_min = js_min(low - span * 0.03, spec.max - span * 0.2);
    zoomed_min = if spec.step >= 1.0 {
        zoomed_min.floor()
    } else {
        (zoomed_min / spec.step).floor() * spec.step
    };
    zoomed_min = js_max(spec.min, zoomed_min);
    if spec.step < 1.0 {
        zoomed_min = fixed_number(zoomed_min, 6);
    }
    if zoomed_min <= spec.min {
        return view(spec.min, false);
    }
    view(if zoom { zoomed_min } else { spec.min }, true)
}
