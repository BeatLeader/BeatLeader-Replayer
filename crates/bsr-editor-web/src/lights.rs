//! Light boxes and keyframe light tracks; `count` = the light group's light count.

use crate::{err, json, kind, parse, Editor};
use bsr_editor::gls::{self, BoxView, PresetParams};
use bsr_editor::model::{ColorBox, Filter, RotationBox, TranslationBox};
use bsr_editor::spread::{self, SpreadPatch};
use bsr_editor::track::{self, GroupTrack, KeyRef, KeyWrite, Prop};
use bsr_editor::Kind;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(getter_with_clone)]
pub struct TrackSamples {
    /// Per sample, per light: RGBA bytes.
    pub colors: Vec<u8>,
    /// Per sample: min and max over the lights of rotation x/y/z, translation x/y/z, fx (14 floats).
    pub ranges: Vec<f32>,
}

#[wasm_bindgen]
impl Editor {
    /// `n` points of an easing curve over 0..1.
    #[wasm_bindgen(js_name = easeCurve)]
    pub fn ease_curve(ease: i32, n: u32) -> Vec<f32> {
        gls::ease_curve(ease, n as usize)
    }

    #[wasm_bindgen(js_name = boxPreview)]
    pub fn box_preview(
        kind_name: &str,
        box_json: &str,
        group_size: i32,
    ) -> Result<Vec<f32>, JsValue> {
        let out = match kind(kind_name)? {
            Kind::LightColor => {
                let light_box: ColorBox = serde_json::from_str(box_json).map_err(err)?;
                gls::preview(&BoxView::from(&light_box), group_size)
            }
            Kind::LightRotation => {
                let light_box: RotationBox = serde_json::from_str(box_json).map_err(err)?;
                gls::preview(&BoxView::from(&light_box), group_size)
            }
            Kind::LightTranslation => {
                let light_box: TranslationBox = serde_json::from_str(box_json).map_err(err)?;
                gls::preview(&BoxView::from(&light_box), group_size)
            }
            _ => return Err(err("not a light box kind")),
        };
        Ok(out
            .iter()
            .flat_map(|element| {
                [
                    element.element as f32,
                    element.delay_beats,
                    element.distribution,
                ]
            })
            .collect())
    }

    pub fn preset(kind_name: &str, params: &str) -> Result<Option<String>, JsValue> {
        let params: PresetParams = serde_json::from_str(params).map_err(err)?;
        Ok(match kind(kind_name)? {
            Kind::LightColor => gls::color_preset(&params).map(|group| json(&group)),
            Kind::LightRotation => gls::rotation_preset(&params).map(|group| json(&group)),
            Kind::LightTranslation => gls::translation_preset(&params).map(|group| json(&group)),
            _ => None,
        })
    }

    #[wasm_bindgen(js_name = presetNames)]
    pub fn preset_names() -> String {
        json(&serde_json::json!({
            "lightColor": gls::COLOR_PRESETS,
            "lightRotation": gls::ROTATION_PRESETS,
            "lightTranslation": gls::TRANSLATION_PRESETS,
        }))
    }

    /// Every key of light group `group`: [{prop, beat, kind, id, box, event, elements, live, filter, spread, ...content}].
    #[wasm_bindgen(js_name = trackKeys)]
    pub fn track_keys(&mut self, group: i32, count: i32) -> String {
        json(&track::keys(&self.project.slot().doc, group, count))
    }

    /// Each light's values at `beat` as the game computes them; `palette` = 18 floats (rgb of color 0, 1, white,
    /// then their boost colors).
    #[wasm_bindgen(js_name = trackValues)]
    pub fn track_values(&mut self, group: i32, count: i32, beat: f64, palette: &[f32]) -> String {
        let scheme = track::scheme(palette);
        json(&track::values(self.track(group, count), beat, &scheme))
    }

    /// `n` samples between beats `from` and `to`.
    #[wasm_bindgen(js_name = trackSamples)]
    pub fn track_samples(
        &mut self,
        group: i32,
        count: i32,
        from: f64,
        to: f64,
        n: u32,
        palette: &[f32],
    ) -> TrackSamples {
        let scheme = track::scheme(palette);
        let samples = track::samples(self.track(group, count), from, to, n as usize, &scheme);
        TrackSamples {
            colors: samples.colors,
            ranges: samples.ranges,
        }
    }

    /// Writes a key (KeyWrite JSON: {prop, beat, elements?, patch, fill, perElement?}) in the open edit.
    #[wasm_bindgen(js_name = setKey)]
    pub fn set_key(&mut self, group: i32, count: i32, write: &str) -> Result<(), JsValue> {
        let write: KeyWrite = parse(write)?;
        self.tracks.clear();
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Key");
        track::write_key(&mut edit, group, count, &write).map_err(err)
    }

    /// Removes the keys at `beat` of one property (or all) on boxes taking only the chosen lights (filter JSON, an
    /// array of light indices, or all).
    #[wasm_bindgen(js_name = removeKeys)]
    pub fn remove_keys(
        &mut self,
        group: i32,
        count: i32,
        prop: Option<String>,
        beat: f64,
        elements: Option<String>,
    ) -> Result<u32, JsValue> {
        let prop: Option<Prop> = match prop {
            Some(name) => Some(parse(&json(&name))?),
            None => None,
        };
        let chosen: Option<Vec<i32>> = match elements {
            Some(text) if text.trim_start().starts_with('[') => Some(parse(&text)?),
            Some(text) => Some(track::filter_elements(&parse::<Filter>(&text)?, count)),
            None => None,
        };
        self.tracks.clear();
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Delete key");
        track::remove_keys_on(&mut edit, group, count, prop, beat, chosen.as_deref())
            .map(|removed| removed as u32)
            .map_err(err)
    }

    /// Moves keys ([{kind, id, box, event}]) by `delta` beats; returns where they are now.
    #[wasm_bindgen(js_name = moveKeys)]
    pub fn move_keys(&mut self, refs: &str, delta: f64) -> Result<String, JsValue> {
        let refs: Vec<KeyRef> = parse(refs)?;
        self.tracks.clear();
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Move keys");
        track::move_keys(&mut edit, &refs, delta)
            .map(|moved| json(&moved))
            .map_err(err)
    }

    #[wasm_bindgen(js_name = deleteKeys)]
    pub fn delete_keys(&mut self, refs: &str) -> Result<u32, JsValue> {
        let refs: Vec<KeyRef> = parse(refs)?;
        self.tracks.clear();
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Delete keys");
        track::delete_keys(&mut edit, &refs)
            .map(|removed| removed as u32)
            .map_err(err)
    }

    /// Changes how the keys' boxes take and spread their lights in a group of `count` (a SpreadPatch: the fields
    /// given); returns the boxes changed.
    #[wasm_bindgen(js_name = setSpread)]
    pub fn set_spread(&mut self, refs: &str, count: i32, patch: &str) -> Result<u32, JsValue> {
        let refs: Vec<KeyRef> = parse(refs)?;
        let patch: SpreadPatch = parse(patch)?;
        self.tracks.clear();
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Change spread");
        spread::set_spread(&mut edit, &refs, count, &patch)
            .map(|changed| changed as u32)
            .map_err(err)
    }

    /// The lights (element indices) a box filter takes in a group of `count`.
    #[wasm_bindgen(js_name = filterElements)]
    pub fn filter_elements(filter: &str, count: i32) -> Result<Vec<i32>, JsValue> {
        let filter: Filter = parse(filter)?;
        Ok(track::filter_elements(&filter, count))
    }

    /// The keys as clipboard parts: [{kind, items: [event box groups holding only them]}].
    #[wasm_bindgen(js_name = copyKeys)]
    pub fn copy_keys(&mut self, refs: &str) -> Result<String, JsValue> {
        let refs: Vec<KeyRef> = parse(refs)?;
        Ok(track::copy_keys(&self.project.slot().doc, &refs))
    }
}

impl Editor {
    fn track(&mut self, group: i32, count: i32) -> &GroupTrack {
        let at = self.project.current;
        let bpm = self.project.info.bpm;
        let key = (
            at,
            self.project.slots[at].history.revision,
            bpm.to_bits(),
            count,
        );
        if self.tracks.get(&group).is_none_or(|cached| cached.0 != key) {
            let track = track::group_track(&self.project.slots[at].doc, bpm, group, count);
            self.tracks.insert(group, (key, track));
        }
        &self.tracks[&group].1
    }
}
