use crate::model::*;
use bsr_format::MapVersion;
use serde_json::value::RawValue;
use std::fmt::Write;

pub type Id = u32;

#[derive(Clone, Debug)]
pub struct Store<T> {
    items: Vec<(Id, T)>,
    sorted: bool,
}

impl<T: Item> Default for Store<T> {
    fn default() -> Self {
        Store {
            items: Vec::new(),
            sorted: true,
        }
    }
}

impl<T: Item> Store<T> {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn push(&mut self, id: Id, item: T) {
        if let Some((_, last)) = self.items.last() {
            if last.beat() > item.beat() {
                self.sorted = false;
            }
        }
        self.items.push((id, item));
    }

    fn position(&self, id: Id) -> Option<usize> {
        self.items.iter().position(|(i, _)| *i == id)
    }

    pub fn get(&self, id: Id) -> Option<&T> {
        self.items.iter().find(|(i, _)| *i == id).map(|(_, t)| t)
    }

    pub fn remove(&mut self, id: Id) -> Option<T> {
        let at = self.position(id)?;
        Some(self.items.remove(at).1)
    }

    pub fn replace(&mut self, id: Id, item: T) -> Option<T> {
        let at = self.position(id)?;
        self.sorted = false;
        Some(std::mem::replace(&mut self.items[at].1, item))
    }

    pub fn sort(&mut self) {
        if !self.sorted {
            self.items.sort_by(|a, b| a.1.beat().total_cmp(&b.1.beat()));
            self.sorted = true;
        }
    }

    pub fn items(&mut self) -> &[(Id, T)] {
        self.sort();
        &self.items
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter().map(|(_, t)| t)
    }

    pub fn entries(&self) -> &[(Id, T)] {
        &self.items
    }
}

pub trait AnyStore {
    fn kind(&self) -> Kind;
    fn count(&self) -> usize;
    fn get_json(&self, id: Id) -> Option<String>;
    fn insert_json(&mut self, id: Id, json: &str) -> Result<(), String>;
    fn remove_json(&mut self, id: Id) -> Option<String>;
    fn list_json(&mut self, out: &mut String);
    fn beat_of(&self, id: Id) -> Option<f64>;
    fn ids_between(&mut self, from: f64, to: f64) -> Vec<Id>;
}

impl<T: Item> AnyStore for Store<T> {
    fn kind(&self) -> Kind {
        T::KIND
    }

    fn count(&self) -> usize {
        self.items.len()
    }

    fn get_json(&self, id: Id) -> Option<String> {
        self.get(id).map(|t| serde_json::to_string(t).unwrap())
    }

    fn insert_json(&mut self, id: Id, json: &str) -> Result<(), String> {
        let item: T = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if !item.beat().is_finite() {
            return Err("the beat is not a number".into());
        }
        if self.position(id).is_some() {
            self.replace(id, item);
        } else {
            self.push(id, item);
        }
        Ok(())
    }

    fn remove_json(&mut self, id: Id) -> Option<String> {
        self.remove(id).map(|t| serde_json::to_string(&t).unwrap())
    }

    fn list_json(&mut self, out: &mut String) {
        self.sort();
        out.push('[');
        for (n, (id, item)) in self.items.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            let body = serde_json::to_string(item).unwrap();
            let _ = write!(out, "{{\"id\":{id},{}", &body[1..]);
        }
        out.push(']');
    }

    fn beat_of(&self, id: Id) -> Option<f64> {
        self.get(id).map(|t| t.beat())
    }

    fn ids_between(&mut self, from: f64, to: f64) -> Vec<Id> {
        self.sort();
        let start = self.items.partition_point(|(_, t)| t.beat() < from);
        self.items[start..]
            .iter()
            .take_while(|(_, t)| t.beat() <= to)
            .map(|(id, _)| *id)
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub keywords: Vec<Keyword>,
    pub use_normal_events_as_compatible: bool,
    pub custom_events: Vec<CustomEvent>,
    pub custom_data: Vec<(String, Raw)>,
    pub njs_events: Vec<NjsEvent>,
}

impl Meta {
    pub fn custom(&self, key: &str) -> Option<&str> {
        self.custom_data
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.get())
    }

    /// Sets a customData key in its place (None removes it).
    pub fn set_custom(&mut self, key: &str, value: Option<Raw>) {
        let at = self.custom_data.iter().position(|(k, _)| k == key);
        match (at, value) {
            (Some(i), Some(v)) => self.custom_data[i].1 = v,
            (None, Some(v)) => self.custom_data.push((key.to_owned(), v)),
            (Some(i), None) => {
                self.custom_data.remove(i);
            }
            (None, None) => {}
        }
    }
}

#[derive(Clone, Debug)]
pub struct Difficulty {
    pub source_version: MapVersion,
    pub notes: Store<Note>,
    pub bombs: Store<Bomb>,
    pub walls: Store<Wall>,
    pub arcs: Store<Arc>,
    pub chains: Store<Chain>,
    pub events: Store<BasicEvent>,
    pub boosts: Store<Boost>,
    pub bpms: Store<Bpm>,
    pub rotations: Store<Rotation>,
    pub light_colors: Store<Group<ColorBox>>,
    pub light_rotations: Store<Group<RotationBox>>,
    pub light_translations: Store<Group<TranslationBox>>,
    pub fx: Store<FxGroup>,
    pub meta: Meta,
    next_id: Id,
}

impl Difficulty {
    pub fn new(source_version: MapVersion) -> Difficulty {
        Difficulty {
            source_version,
            notes: Store::default(),
            bombs: Store::default(),
            walls: Store::default(),
            arcs: Store::default(),
            chains: Store::default(),
            events: Store::default(),
            boosts: Store::default(),
            bpms: Store::default(),
            rotations: Store::default(),
            light_colors: Store::default(),
            light_rotations: Store::default(),
            light_translations: Store::default(),
            fx: Store::default(),
            meta: Meta::default(),
            next_id: 1,
        }
    }

    pub fn next_id(&mut self) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn store(&mut self, kind: Kind) -> &mut dyn AnyStore {
        match kind {
            Kind::Note => &mut self.notes,
            Kind::Bomb => &mut self.bombs,
            Kind::Wall => &mut self.walls,
            Kind::Arc => &mut self.arcs,
            Kind::Chain => &mut self.chains,
            Kind::Event => &mut self.events,
            Kind::Boost => &mut self.boosts,
            Kind::Bpm => &mut self.bpms,
            Kind::Rotation => &mut self.rotations,
            Kind::LightColor => &mut self.light_colors,
            Kind::LightRotation => &mut self.light_rotations,
            Kind::LightTranslation => &mut self.light_translations,
            Kind::Fx => &mut self.fx,
        }
    }

    pub fn sort_all(&mut self) {
        self.notes.sort();
        self.bombs.sort();
        self.walls.sort();
        self.arcs.sort();
        self.chains.sort();
        self.events.sort();
        self.boosts.sort();
        self.bpms.sort();
        self.rotations.sort();
        self.light_colors.sort();
        self.light_rotations.sort();
        self.light_translations.sort();
        self.fx.sort();
    }

    pub fn has_gls(&self) -> bool {
        !self.light_colors.is_empty()
            || !self.light_rotations.is_empty()
            || !self.light_translations.is_empty()
            || !self.fx.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Target {
    Object(Kind, Id),
    /// A difficulty customData key (Chroma's environment list).
    Custom(String),
}

#[derive(Clone, Debug)]
struct Change {
    target: Target,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Clone, Debug)]
struct Step {
    label: String,
    changes: Vec<Change>,
    id: u64,
}

#[derive(Default)]
pub struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
    open: Option<Step>,
    pub revision: u64,
}

pub struct Editing<'a> {
    pub diff: &'a mut Difficulty,
    history: &'a mut History,
}

impl History {
    pub fn begin<'a>(&'a mut self, diff: &'a mut Difficulty, label: &str) -> Editing<'a> {
        if self.open.is_none() {
            self.open = Some(Step {
                label: label.to_string(),
                changes: Vec::new(),
                id: 0,
            });
        }
        Editing {
            diff,
            history: self,
        }
    }

    pub fn commit(&mut self) -> bool {
        let Some(mut step) = self.open.take() else {
            return false;
        };
        if step.changes.is_empty() {
            return false;
        }
        self.revision += 1;
        step.id = self.revision;
        self.done.push(step);
        self.undone.clear();
        true
    }

    /// Where the history stands: the same after undoing back to it, 0 at the start.
    pub fn state(&self) -> u64 {
        self.done.last().map_or(0, |step| step.id)
    }

    fn apply(diff: &mut Difficulty, changes: &[Change], forward: bool) -> Vec<Kind> {
        let mut kinds = Vec::new();
        let ordered: Box<dyn Iterator<Item = &Change>> = if forward {
            Box::new(changes.iter())
        } else {
            Box::new(changes.iter().rev())
        };
        for c in ordered {
            let value = if forward { &c.after } else { &c.before };
            match &c.target {
                Target::Object(kind, id) => {
                    let store = diff.store(*kind);
                    match value {
                        Some(json) => {
                            let _ = store.insert_json(*id, json);
                        }
                        None => {
                            store.remove_json(*id);
                        }
                    }
                    if !kinds.contains(kind) {
                        kinds.push(*kind);
                    }
                }
                Target::Custom(key) => {
                    let raw = value
                        .as_ref()
                        .and_then(|v| RawValue::from_string(v.clone()).ok());
                    diff.meta.set_custom(key, raw);
                }
            }
        }
        kinds
    }

    /// Takes the open step's changes back and drops it: nothing to undo or redo.
    pub fn discard(&mut self, diff: &mut Difficulty) -> Vec<Kind> {
        let Some(step) = self.open.take() else {
            return Vec::new();
        };
        if step.changes.is_empty() {
            return Vec::new();
        }
        self.revision += 1;
        Self::apply(diff, &step.changes, false)
    }

    pub fn undo(&mut self, diff: &mut Difficulty) -> Option<(String, Vec<Kind>)> {
        self.commit();
        let step = self.done.pop()?;
        let kinds = Self::apply(diff, &step.changes, false);
        let label = step.label.clone();
        self.undone.push(step);
        self.revision += 1;
        Some((label, kinds))
    }

    pub fn redo(&mut self, diff: &mut Difficulty) -> Option<(String, Vec<Kind>)> {
        self.commit();
        let step = self.undone.pop()?;
        let kinds = Self::apply(diff, &step.changes, true);
        let label = step.label.clone();
        self.done.push(step);
        self.revision += 1;
        Some((label, kinds))
    }

    pub fn can_undo(&self) -> Option<&str> {
        self.open
            .as_ref()
            .filter(|s| !s.changes.is_empty())
            .or(self.done.last())
            .map(|s| s.label.as_str())
    }

    pub fn can_redo(&self) -> Option<&str> {
        self.undone.last().map(|s| s.label.as_str())
    }
}

impl Editing<'_> {
    fn record(&mut self, target: Target, before: Option<String>, after: Option<String>) {
        let step = self.history.open.as_mut().expect("an open step");
        if let Some(c) = step.changes.iter_mut().find(|c| c.target == target) {
            c.after = after;
        } else {
            step.changes.push(Change {
                target,
                before,
                after,
            });
        }
    }

    pub fn add(&mut self, kind: Kind, json: &str) -> Result<Id, String> {
        let id = self.diff.next_id();
        self.diff.store(kind).insert_json(id, json)?;
        let after = self.diff.store(kind).get_json(id);
        self.record(Target::Object(kind, id), None, after);
        Ok(id)
    }

    pub fn set(&mut self, kind: Kind, id: Id, json: &str) -> Result<(), String> {
        let store = self.diff.store(kind);
        let before = store.get_json(id).ok_or("no such object")?;
        store.insert_json(id, json)?;
        let after = store.get_json(id);
        self.record(Target::Object(kind, id), Some(before), after);
        Ok(())
    }

    pub fn remove(&mut self, kind: Kind, id: Id) -> bool {
        match self.diff.store(kind).remove_json(id) {
            Some(before) => {
                self.record(Target::Object(kind, id), Some(before), None);
                true
            }
            None => false,
        }
    }

    /// Sets a difficulty customData key to JSON text (None removes it).
    pub fn set_custom(&mut self, key: &str, json: Option<&str>) -> Result<(), String> {
        let raw = json
            .map(|j| RawValue::from_string(j.trim().to_owned()))
            .transpose()
            .map_err(|e| e.to_string())?;
        let before = self.diff.meta.custom(key).map(str::to_owned);
        let after = raw.as_ref().map(|r| r.get().to_owned());
        if before == after {
            return Ok(());
        }
        self.diff.meta.set_custom(key, raw);
        self.record(Target::Custom(key.to_owned()), before, after);
        Ok(())
    }
}
