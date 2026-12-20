//! The four light box kinds behind one interface.

use super::{KeyContent, KeyRef, Transition};
use crate::doc::{Difficulty, Editing, Id, Store};
use crate::model::*;
use crate::spread::Shaped;
use bsr_format::beatmap as fmt;
use serde::Serialize;
use std::collections::BTreeMap;

pub(crate) trait LightBox: Clone + Shaped {
    type Event: Clone;
    fn filter(&self) -> &Filter;
    fn axis(&self) -> i32;
    fn events(&self) -> &Vec<Self::Event>;
    fn events_mut(&mut self) -> &mut Vec<Self::Event>;
    fn create(filter: Filter, axis: i32, events: Vec<Self::Event>) -> Self;
    fn beat_of(event: &Self::Event) -> f64;
    fn set_beat(event: &mut Self::Event, beat: f64);
    fn content(event: &Self::Event) -> KeyContent;
    fn apply(event: &mut Self::Event, content: &KeyContent);
    fn new_event(beat: f64, content: &KeyContent) -> Self::Event;
}

pub(crate) trait LightGroup: Item {
    type Box: LightBox;
    fn group_id(&self) -> i32;
    fn boxes(&self) -> &Vec<Self::Box>;
    fn boxes_mut(&mut self) -> &mut Vec<Self::Box>;
    fn create(beat: f64, group_id: i32, boxes: Vec<Self::Box>) -> Self;
    fn store(diff: &Difficulty) -> &Store<Self>;
}

/// Ease-style transitions of rotation, translation and fx events: `p` use previous, `e` easing (-1 none).
fn eased_content(p: i32, e: i32) -> KeyContent {
    KeyContent {
        transition: Some(if p == 1 {
            Transition::Extend
        } else if e == -1 {
            Transition::Hold
        } else {
            Transition::Ease
        }),
        ease: Some(e),
        ..KeyContent::default()
    }
}

fn apply_eased(p: &mut i32, e: &mut i32, content: &KeyContent) {
    match content.transition {
        Some(Transition::Hold) => {
            *p = 0;
            *e = -1;
        }
        Some(Transition::Ease) => {
            *p = 0;
            *e = content
                .ease
                .filter(|&ease| ease >= 0)
                .unwrap_or(if *e >= 0 { *e } else { 0 });
        }
        Some(Transition::Extend) => *p = 1,
        None => {
            if let Some(ease) = content.ease {
                *e = ease;
            }
        }
    }
}

impl LightBox for ColorBox {
    type Event = ColorEvent;
    fn filter(&self) -> &Filter {
        &self.f
    }
    fn axis(&self) -> i32 {
        0
    }
    fn events(&self) -> &Vec<ColorEvent> {
        &self.e
    }
    fn events_mut(&mut self) -> &mut Vec<ColorEvent> {
        &mut self.e
    }
    fn create(f: Filter, _axis: i32, e: Vec<ColorEvent>) -> Self {
        ColorBox {
            f,
            w: 0.0,
            d: 1,
            r: 0.0,
            t: 1,
            b: 0,
            i: 0,
            e,
        }
    }
    fn beat_of(event: &ColorEvent) -> f64 {
        event.b
    }
    fn set_beat(event: &mut ColorEvent, beat: f64) {
        event.b = beat;
    }
    fn content(event: &ColorEvent) -> KeyContent {
        KeyContent {
            transition: Some(match event.i {
                1 => Transition::Ease,
                2 => Transition::Extend,
                _ => Transition::Hold,
            }),
            ease: Some(if event.i == 1 { 0 } else { -1 }),
            color: Some(event.c),
            brightness: Some(event.s),
            strobe: Some(event.f),
            strobe_brightness: Some(event.sb),
            strobe_fade: Some(event.sf > 0),
            ..KeyContent::default()
        }
    }
    fn apply(event: &mut ColorEvent, content: &KeyContent) {
        if let Some(transition) = content.transition {
            let i = match transition {
                Transition::Hold => 0,
                Transition::Ease => 1,
                Transition::Extend => 2,
            };
            if i != event.i {
                event.i = i;
                event.e = None;
            }
        }
        if let Some(color) = content.color {
            event.c = color;
        }
        if let Some(brightness) = content.brightness {
            event.s = brightness;
        }
        if let Some(strobe) = content.strobe {
            event.f = strobe;
        }
        if let Some(strobe_brightness) = content.strobe_brightness {
            event.sb = strobe_brightness;
        }
        if let Some(strobe_fade) = content.strobe_fade {
            event.sf = strobe_fade as i32;
        }
    }
    fn new_event(b: f64, content: &KeyContent) -> ColorEvent {
        let mut event = ColorEvent {
            b,
            i: 0,
            c: 0,
            s: 1.0,
            f: 0,
            sb: 0.0,
            sf: 0,
            e: None,
        };
        Self::apply(&mut event, content);
        event
    }
}

impl LightBox for RotationBox {
    type Event = RotationEvent;
    fn filter(&self) -> &Filter {
        &self.f
    }
    fn axis(&self) -> i32 {
        self.a
    }
    fn events(&self) -> &Vec<RotationEvent> {
        &self.l
    }
    fn events_mut(&mut self) -> &mut Vec<RotationEvent> {
        &mut self.l
    }
    fn create(f: Filter, a: i32, l: Vec<RotationEvent>) -> Self {
        RotationBox {
            f,
            w: 0.0,
            d: 1,
            s: 0.0,
            t: 1,
            b: 0,
            i: 0,
            a,
            r: 0,
            l,
        }
    }
    fn beat_of(event: &RotationEvent) -> f64 {
        event.b
    }
    fn set_beat(event: &mut RotationEvent, beat: f64) {
        event.b = beat;
    }
    fn content(event: &RotationEvent) -> KeyContent {
        KeyContent {
            value: Some(event.r),
            loops: Some(event.l),
            direction: Some(event.o),
            ..eased_content(event.p, event.e)
        }
    }
    fn apply(event: &mut RotationEvent, content: &KeyContent) {
        apply_eased(&mut event.p, &mut event.e, content);
        if let Some(value) = content.value {
            event.r = value;
        }
        if let Some(loops) = content.loops {
            event.l = loops;
        }
        if let Some(direction) = content.direction {
            event.o = direction;
        }
    }
    fn new_event(b: f64, content: &KeyContent) -> RotationEvent {
        let mut event = RotationEvent {
            b,
            p: 0,
            e: -1,
            l: 0,
            r: 0.0,
            o: 0,
        };
        Self::apply(&mut event, content);
        event
    }
}

impl LightBox for TranslationBox {
    type Event = TranslationEvent;
    fn filter(&self) -> &Filter {
        &self.f
    }
    fn axis(&self) -> i32 {
        self.a
    }
    fn events(&self) -> &Vec<TranslationEvent> {
        &self.l
    }
    fn events_mut(&mut self) -> &mut Vec<TranslationEvent> {
        &mut self.l
    }
    fn create(f: Filter, a: i32, l: Vec<TranslationEvent>) -> Self {
        TranslationBox {
            f,
            w: 0.0,
            d: 1,
            s: 0.0,
            t: 1,
            b: 0,
            i: 0,
            a,
            r: 0,
            l,
        }
    }
    fn beat_of(event: &TranslationEvent) -> f64 {
        event.b
    }
    fn set_beat(event: &mut TranslationEvent, beat: f64) {
        event.b = beat;
    }
    fn content(event: &TranslationEvent) -> KeyContent {
        KeyContent {
            value: Some(event.t),
            ..eased_content(event.p, event.e)
        }
    }
    fn apply(event: &mut TranslationEvent, content: &KeyContent) {
        apply_eased(&mut event.p, &mut event.e, content);
        if let Some(value) = content.value {
            event.t = value;
        }
    }
    fn new_event(b: f64, content: &KeyContent) -> TranslationEvent {
        let mut event = TranslationEvent {
            b,
            p: 0,
            e: -1,
            t: 0.0,
        };
        Self::apply(&mut event, content);
        event
    }
}

impl LightBox for FxBox {
    type Event = FxEvent;
    fn filter(&self) -> &Filter {
        &self.f
    }
    fn axis(&self) -> i32 {
        0
    }
    fn events(&self) -> &Vec<FxEvent> {
        &self.l
    }
    fn events_mut(&mut self) -> &mut Vec<FxEvent> {
        &mut self.l
    }
    fn create(f: Filter, _axis: i32, l: Vec<FxEvent>) -> Self {
        FxBox {
            f,
            w: 0.0,
            d: 1,
            s: 0.0,
            t: 1,
            b: 0,
            i: 0,
            l,
        }
    }
    fn beat_of(event: &FxEvent) -> f64 {
        event.b
    }
    fn set_beat(event: &mut FxEvent, beat: f64) {
        event.b = beat;
    }
    fn content(event: &FxEvent) -> KeyContent {
        KeyContent {
            value: Some(event.v),
            ..eased_content(event.p, event.i)
        }
    }
    fn apply(event: &mut FxEvent, content: &KeyContent) {
        apply_eased(&mut event.p, &mut event.i, content);
        if let Some(value) = content.value {
            event.v = value;
        }
    }
    fn new_event(b: f64, content: &KeyContent) -> FxEvent {
        let mut event = FxEvent {
            b,
            p: 0,
            i: -1,
            v: 0.0,
        };
        Self::apply(&mut event, content);
        event
    }
}

macro_rules! light_group {
    ($box:ty, $store:ident) => {
        impl LightGroup for Group<$box> {
            type Box = $box;
            fn group_id(&self) -> i32 {
                self.g
            }
            fn boxes(&self) -> &Vec<$box> {
                &self.e
            }
            fn boxes_mut(&mut self) -> &mut Vec<$box> {
                &mut self.e
            }
            fn create(b: f64, g: i32, e: Vec<$box>) -> Self {
                Group {
                    b,
                    g,
                    e,
                    custom_data: None,
                }
            }
            fn store(diff: &Difficulty) -> &Store<Self> {
                &diff.$store
            }
        }
    };
}

light_group!(ColorBox, light_colors);
light_group!(RotationBox, light_rotations);
light_group!(TranslationBox, light_translations);

impl LightGroup for FxGroup {
    type Box = FxBox;
    fn group_id(&self) -> i32 {
        self.g
    }
    fn boxes(&self) -> &Vec<FxBox> {
        &self.e
    }
    fn boxes_mut(&mut self) -> &mut Vec<FxBox> {
        &mut self.e
    }
    fn create(b: f64, g: i32, e: Vec<FxBox>) -> Self {
        FxGroup {
            b,
            g,
            t: fmt::FX_FLOAT,
            e,
            custom_data: None,
        }
    }
    fn store(diff: &Difficulty) -> &Store<Self> {
        &diff.fx
    }
}

pub(super) type ColorGroup = Group<ColorBox>;
pub(super) type RotationGroup = Group<RotationBox>;
pub(super) type TranslationGroup = Group<TranslationBox>;

pub(super) type BoxOf<G> = <G as LightGroup>::Box;
pub(super) type EventOf<G> = <<G as LightGroup>::Box as LightBox>::Event;

/// The light group's event box groups of one kind, in the order the game takes them (by beat, file order on ties).
pub(super) fn ordered<G: LightGroup>(diff: &Difficulty, group_id: i32) -> Vec<(Id, &G)> {
    let mut out: Vec<(Id, &G)> = G::store(diff)
        .entries()
        .iter()
        .filter(|(_, group)| group.group_id() == group_id)
        .map(|(id, group)| (*id, group))
        .collect();
    out.sort_by(|a, b| a.1.beat().total_cmp(&b.1.beat()));
    out
}

pub(super) fn json<T: Serialize>(item: &T) -> String {
    serde_json::to_string(item).unwrap()
}

pub(crate) fn get<G: LightGroup>(diff: &Difficulty, id: Id) -> Result<G, String> {
    G::store(diff)
        .get(id)
        .cloned()
        .ok_or_else(|| format!("no {} {id}", G::KIND.name()))
}

/// Writes a changed group; one left without boxes is removed. A map's own empty boxes stay: they still take lights.
pub(crate) fn put<G: LightGroup>(edit: &mut Editing, id: Id, group: G) -> Result<(), String> {
    if group.boxes().is_empty() {
        edit.remove(G::KIND, id);
        Ok(())
    } else {
        edit.set(G::KIND, id, &json(&group))
    }
}

pub(super) fn add<G: LightGroup>(edit: &mut Editing, group: G) -> Result<Id, String> {
    edit.add(G::KIND, &json(&group))
}

/// Per event box group, the (box, event) pairs of the refs of one kind, sorted.
pub(crate) fn by_group(refs: &[KeyRef], kind: Kind) -> BTreeMap<Id, Vec<(usize, usize)>> {
    let mut out: BTreeMap<Id, Vec<(usize, usize)>> = BTreeMap::new();
    for key in refs.iter().filter(|key| key.kind == kind) {
        out.entry(key.id)
            .or_default()
            .push((key.box_index, key.event));
    }
    for list in out.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    out
}
