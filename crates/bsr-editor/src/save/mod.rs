mod v2;
mod v3;
mod v4;
mod v4_info;

pub(crate) use v2::{difficulty_v2, info_v2};
pub use v3::difficulty_v3;
pub(crate) use v3::difficulty_v3_with_warnings;
pub(crate) use v4::{audio_v4, bpm_data_v4, difficulty_v4};
pub(crate) use v4_info::{info_v4, V4Names};

use crate::doc::{Difficulty, Store};
use crate::model::*;
use serde::Serialize;
use std::fmt::Write;

fn quote(text: &str) -> String {
    serde_json::to_string(text).unwrap()
}

fn num(v: f64) -> String {
    if v.is_finite() {
        serde_json::to_string(&v).unwrap()
    } else {
        "0".into()
    }
}

struct Obj(String);

impl Obj {
    fn new() -> Obj {
        Obj(String::from("{"))
    }

    fn raw(mut self, key: &str, value: impl AsRef<str>) -> Obj {
        if self.0.len() > 1 {
            self.0.push(',');
        }
        let _ = write!(self.0, "{}:{}", quote(key), value.as_ref());
        self
    }

    fn opt(self, key: &str, value: Option<&Raw>) -> Obj {
        match value {
            Some(v) => self.raw(key, v.get()),
            None => self,
        }
    }

    /// v4 files leave zeros out, as the game's editor writes them (JsonUtility reads a missing field as 0).
    fn int(self, key: &str, value: i32) -> Obj {
        if value == 0 {
            self
        } else {
            self.raw(key, value.to_string())
        }
    }

    fn float(self, key: &str, value: f64) -> Obj {
        if value == 0.0 || !value.is_finite() {
            self
        } else {
            self.raw(key, num(value))
        }
    }

    fn end(mut self) -> String {
        self.0.push('}');
        self.0
    }
}

fn list<T>(items: impl IntoIterator<Item = T>, mut f: impl FnMut(T) -> String) -> String {
    let mut out = String::from("[");
    for (n, item) in items.into_iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push_str(&f(item));
    }
    out.push(']');
    out
}

fn to_json<T: Serialize>(item: &T) -> String {
    serde_json::to_string(item).unwrap()
}

fn split<T: Item>(store: &Store<T>, fake: impl Fn(&T) -> bool) -> (Vec<T>, Vec<T>) {
    let mut real = Vec::new();
    let mut fakes = Vec::new();
    for item in store.iter() {
        if fake(item) {
            fakes.push(item.clone());
        } else {
            real.push(item.clone());
        }
    }
    (real, fakes)
}

fn unfake<T>(mut items: Vec<T>, clear: impl Fn(&mut T)) -> Vec<T> {
    items.iter_mut().for_each(clear);
    items
}

/// What v2 / v3 files cannot hold.
fn v4_only(diff: &Difficulty) -> Vec<String> {
    let mut warnings = Vec::new();
    if !diff.meta.njs_events.is_empty() {
        warnings.push(format!(
            "{} NJS events are dropped: only v4 maps have them.",
            diff.meta.njs_events.len()
        ));
    }
    let eased = diff
        .light_colors
        .iter()
        .flat_map(|g| &g.e)
        .flat_map(|b| &b.e)
        .filter(|e| e.e.is_some())
        .count();
    if eased > 0 {
        warnings.push(format!(
            "{eased} color events lose their v4 easing (v3 color transitions are linear)."
        ));
    }
    warnings
}
