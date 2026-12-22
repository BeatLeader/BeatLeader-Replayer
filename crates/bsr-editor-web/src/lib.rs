#![cfg(target_arch = "wasm32")]

mod lights;
mod song;

use bsr_editor::info::InfoDoc;
use bsr_editor::track::GroupTrack;
use bsr_editor::{Kind, Project};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

fn err(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&error.to_string())
}

fn kind(name: &str) -> Result<Kind, JsValue> {
    Kind::from_name(name).ok_or_else(|| err(format!("unknown kind {name}")))
}

fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap()
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, JsValue> {
    serde_json::from_str(text).map_err(err)
}

fn kind_names(kinds: &[Kind]) -> Vec<&'static str> {
    kinds.iter().map(|kind| kind.name()).collect()
}

/// A light group's expanded timelines, kept while the difficulty, its revision, the info BPM and the size match.
type TrackKey = (usize, u64, u64, i32);

#[wasm_bindgen]
pub struct Editor {
    project: Project,
    tracks: HashMap<i32, (TrackKey, GroupTrack)>,
}

fn pairs(files: Vec<(String, Vec<u8>)>) -> js_sys::Array {
    files
        .into_iter()
        .map(|(name, bytes)| {
            js_sys::Array::of2(
                &JsValue::from_str(&name),
                &js_sys::Uint8Array::from(bytes.as_slice()),
            )
        })
        .collect()
}

fn files_of(names: Vec<String>, blobs: js_sys::Array) -> Vec<(String, Vec<u8>)> {
    names
        .into_iter()
        .zip(blobs.iter())
        .map(|(name, blob)| (name, js_sys::Uint8Array::new(&blob).to_vec()))
        .collect()
}

#[wasm_bindgen]
impl Editor {
    #[wasm_bindgen(js_name = fromZip)]
    pub fn from_zip(bytes: &[u8]) -> Result<Editor, JsValue> {
        Ok(Editor::with(Project::from_zip(bytes).map_err(err)?))
    }

    #[wasm_bindgen(js_name = fromFiles)]
    pub fn from_files(names: Vec<String>, blobs: js_sys::Array) -> Result<Editor, JsValue> {
        Ok(Editor::with(
            Project::from_files(files_of(names, blobs)).map_err(err)?,
        ))
    }

    #[wasm_bindgen(js_name = newMap)]
    pub fn new_map(song_filename: &str, song: Vec<u8>, bpm: f64) -> Editor {
        Editor::with(Project::new_map(song_filename, song, bpm))
    }

    /// The whole map's zip after an open from part of it (Project::add_files): true when a difficulty came in.
    #[wasm_bindgen(js_name = addZip)]
    pub fn add_zip(&mut self, bytes: &[u8]) -> Result<bool, JsValue> {
        self.tracks.clear();
        self.project.add_zip(bytes).map_err(err)
    }

    /// More of a map opened from part of it (Project::add_files): true when a difficulty came in.
    #[wasm_bindgen(js_name = addFiles)]
    pub fn add_files(&mut self, names: Vec<String>, blobs: js_sys::Array) -> bool {
        self.tracks.clear();
        self.project.add_files(files_of(names, blobs))
    }

    /// [[name, path], ...]: a difficulty's files the map lacks in BeatLeader's map mirror (Project::mirror_files).
    #[wasm_bindgen(js_name = mirrorFiles)]
    pub fn mirror_files(&self, characteristic: &str, difficulty: &str) -> js_sys::Array {
        self.project
            .mirror_files(characteristic, difficulty)
            .into_iter()
            .map(|(name, path)| {
                js_sys::Array::of2(&JsValue::from_str(&name), &JsValue::from_str(&path))
            })
            .collect()
    }

    pub fn warnings(&self) -> String {
        json(&self.project.warnings)
    }

    /// `{name: {boost, colors}}` from environments.json.
    #[wasm_bindgen(js_name = setEnvironments)]
    pub fn set_environments(&mut self, text: &str) -> Result<(), JsValue> {
        self.project.environments = parse(text)?;
        Ok(())
    }

    pub fn info(&self) -> String {
        json(&self.project.info)
    }

    #[wasm_bindgen(js_name = setInfo)]
    pub fn set_info(&mut self, text: &str) -> Result<(), JsValue> {
        let info: InfoDoc = serde_json::from_str(text).map_err(err)?;
        self.project.info = info;
        Ok(())
    }

    pub fn difficulties(&mut self) -> String {
        let current = self.project.current;
        let mut out = Vec::new();
        for index in 0..self.project.slots.len() {
            let filename = self.project.filename(index);
            let version = format!("{:?}", self.project.version(index));
            let slot = &mut self.project.slots[index];
            let mut counts = serde_json::Map::new();
            for kind in Kind::ALL {
                counts.insert(kind.name().into(), slot.doc.store(kind).count().into());
            }
            out.push(serde_json::json!({
                "characteristic": slot.characteristic,
                "difficulty": slot.difficulty,
                "version": version,
                "filename": filename,
                "current": index == current,
                "counts": counts,
            }));
        }
        json(&out)
    }

    pub fn select(&mut self, characteristic: &str, difficulty: &str) -> bool {
        self.project.select(characteristic, difficulty)
    }

    #[wasm_bindgen(js_name = addDifficulty)]
    pub fn add_difficulty(
        &mut self,
        characteristic: &str,
        difficulty: &str,
        copy_current: bool,
    ) -> Result<(), JsValue> {
        self.project
            .add_difficulty(characteristic, difficulty, copy_current)
            .map_err(err)
    }

    #[wasm_bindgen(js_name = removeDifficulty)]
    pub fn remove_difficulty(
        &mut self,
        characteristic: &str,
        difficulty: &str,
    ) -> Result<(), JsValue> {
        self.project
            .remove_difficulty(characteristic, difficulty)
            .map_err(err)
    }

    pub fn environment(&self) -> String {
        let slot = &self.project.slots[self.project.current];
        self.project
            .info
            .environment_for(&slot.characteristic, &slot.difficulty)
            .to_string()
    }

    pub fn list(&mut self, kind_name: &str) -> Result<String, JsValue> {
        let kind = kind(kind_name)?;
        let mut out = String::new();
        self.project.slot().doc.store(kind).list_json(&mut out);
        Ok(out)
    }

    pub fn get(&mut self, kind_name: &str, id: u32) -> Result<Option<String>, JsValue> {
        let kind = kind(kind_name)?;
        Ok(self.project.slot().doc.store(kind).get_json(id))
    }

    #[wasm_bindgen(js_name = idsBetween)]
    pub fn ids_between(
        &mut self,
        kind_name: &str,
        from: f64,
        to: f64,
    ) -> Result<Vec<u32>, JsValue> {
        let kind = kind(kind_name)?;
        Ok(self.project.slot().doc.store(kind).ids_between(from, to))
    }

    pub fn begin(&mut self, label: &str) {
        let slot = self.project.slot();
        slot.history.begin(&mut slot.doc, label);
    }

    pub fn add(&mut self, kind_name: &str, text: &str) -> Result<u32, JsValue> {
        let kind = kind(kind_name)?;
        self.tracks.clear();
        let slot = self.project.slot();
        slot.history
            .begin(&mut slot.doc, "Add")
            .add(kind, text)
            .map_err(err)
    }

    pub fn set(&mut self, kind_name: &str, id: u32, text: &str) -> Result<(), JsValue> {
        let kind = kind(kind_name)?;
        self.tracks.clear();
        let slot = self.project.slot();
        slot.history
            .begin(&mut slot.doc, "Change")
            .set(kind, id, text)
            .map_err(err)
    }

    pub fn remove(&mut self, kind_name: &str, id: u32) -> Result<bool, JsValue> {
        let kind = kind(kind_name)?;
        self.tracks.clear();
        let slot = self.project.slot();
        Ok(slot.history.begin(&mut slot.doc, "Delete").remove(kind, id))
    }

    pub fn commit(&mut self) -> bool {
        self.project.slot().history.commit()
    }

    /// Takes the open edit back unrecorded; returns the kinds it touched.
    pub fn discard(&mut self) -> String {
        self.tracks.clear();
        let slot = self.project.slot();
        let kinds = slot.history.discard(&mut slot.doc);
        json(&kind_names(&kinds))
    }

    pub fn undo(&mut self) -> Option<String> {
        let slot = self.project.slot();
        slot.history.undo(&mut slot.doc).map(|(label, kinds)| {
            json(&serde_json::json!({"label": label, "kinds": kind_names(&kinds)}))
        })
    }

    pub fn redo(&mut self) -> Option<String> {
        let slot = self.project.slot();
        slot.history.redo(&mut slot.doc).map(|(label, kinds)| {
            json(&serde_json::json!({"label": label, "kinds": kind_names(&kinds)}))
        })
    }

    pub fn history(&mut self) -> String {
        let history = &self.project.slot().history;
        json(&serde_json::json!({
            "undo": history.can_undo(),
            "redo": history.can_redo(),
            "revision": history.revision,
            "state": history.state(),
        }))
    }

    #[wasm_bindgen(js_name = beatToTime)]
    pub fn beat_to_time(&self, beat: f64) -> f64 {
        self.project.tempo().time(beat)
    }

    #[wasm_bindgen(js_name = timeToBeat)]
    pub fn time_to_beat(&self, time: f64) -> f64 {
        self.project.tempo().beat(time)
    }

    pub fn tempo(&self) -> String {
        let regions: Vec<serde_json::Value> = self
            .project
            .tempo()
            .regions
            .iter()
            .map(|region| {
                serde_json::json!({"beat": region.beat, "time": region.time, "bpm": region.bpm})
            })
            .collect();
        json(&regions)
    }

    /// "legacy" (v2 / v3) or "v4".
    pub fn format(&self) -> String {
        json(&self.project.format).trim_matches('"').to_string()
    }

    #[wasm_bindgen(js_name = setFormat)]
    pub fn set_format(&mut self, name: &str) -> Result<(), JsValue> {
        self.project.format =
            serde_json::from_value(serde_json::Value::String(name.into())).map_err(err)?;
        Ok(())
    }

    /// Info.dat and the current difficulty's files as [name, bytes] pairs.
    #[wasm_bindgen(js_name = previewFiles)]
    pub fn preview_files(&mut self) -> js_sys::Array {
        pairs(self.project.preview_files())
    }

    /// Info.dat, the audio data file (v4) and every difficulty's files as [name, bytes] pairs.
    #[wasm_bindgen(js_name = mapFiles)]
    pub fn map_files(&mut self) -> js_sys::Array {
        pairs(self.project.map_files().0)
    }

    #[wasm_bindgen(js_name = exportZip)]
    pub fn export_zip(&mut self) -> Vec<u8> {
        self.project.export_zip().0
    }

    #[wasm_bindgen(js_name = exportWarnings)]
    pub fn export_warnings(&mut self) -> String {
        json(&self.project.export().1)
    }

    /// The zip's files as [name, bytes] pairs, then its warnings (JSON).
    #[wasm_bindgen(js_name = exportFiles)]
    pub fn export_files(&mut self) -> js_sys::Array {
        let (files, warnings) = self.project.export();
        js_sys::Array::of2(&pairs(files), &JsValue::from_str(&json(&warnings)))
    }

    pub fn file(&self, name: &str) -> Option<Vec<u8>> {
        self.project.file(name).map(<[u8]>::to_vec)
    }

    #[wasm_bindgen(js_name = setFile)]
    pub fn set_file(&mut self, name: &str, bytes: Vec<u8>) {
        self.tracks.clear();
        self.project.set_file(name, bytes);
    }

    /// The cover's file name, as Info.dat names it now.
    #[wasm_bindgen(js_name = setCover)]
    pub fn set_cover(&mut self, bytes: Vec<u8>) -> Result<String, JsValue> {
        self.project.set_cover(bytes).map_err(err)
    }

    #[wasm_bindgen(js_name = removeCover)]
    pub fn remove_cover(&mut self) {
        self.project.remove_cover();
    }

    #[wasm_bindgen(js_name = fileNames)]
    pub fn file_names(&self) -> Vec<String> {
        self.project
            .files
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The 3D view's Chroma environment list.
    #[wasm_bindgen(js_name = envEnhancement)]
    pub fn env_enhancement(&mut self) -> String {
        bsr_editor::environment::environment(&self.project.slot().doc)
    }

    /// In the open edit: one undo step with what else it changes.
    #[wasm_bindgen(js_name = setEnvEnhancement)]
    pub fn set_env_enhancement(&mut self, entries: &str) -> Result<(), JsValue> {
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Environment");
        bsr_editor::environment::set_environment(&mut edit, entries)
            .map_err(|error| JsValue::from_str(&error))
    }

    /// The difficulty's bookmarks as JSON `[{"b": beat, "n": name, "c": [r, g, b, a]?}]`.
    pub fn bookmarks(&mut self) -> String {
        bsr_editor::bookmarks::bookmarks(&self.project.slot().doc)
    }

    /// Replaces the difficulty's bookmarks in the open edit.
    #[wasm_bindgen(js_name = setBookmarks)]
    pub fn set_bookmarks(&mut self, entries: &str) -> Result<(), JsValue> {
        let slot = self.project.slot();
        let mut edit = slot.history.begin(&mut slot.doc, "Bookmarks");
        bsr_editor::bookmarks::set_bookmarks(&mut edit, entries)
            .map_err(|error| JsValue::from_str(&error))
    }
}

impl Editor {
    fn with(project: Project) -> Editor {
        Editor {
            project,
            tracks: HashMap::new(),
        }
    }
}
