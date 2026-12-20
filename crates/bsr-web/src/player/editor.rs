use wasm_bindgen::prelude::*;

use super::Player;

/// The map editor's 3D view.
#[wasm_bindgen]
impl Player {
    /// Marks the map editor session active or inactive (disables distortion effects in edit & quick preview).
    pub fn set_editor_active(&mut self, active: bool) {
        self.core.set_editor_active(active)
    }

    /// Updates whether the editor is actively playing (gates the note-pass grid pulse).
    pub fn set_editor_playing(&mut self, playing: bool) {
        self.core.set_editor_playing(playing)
    }

    /// [x, y, z, qx, qy, qz, qw, fov] (Unity space) in place of every other camera; empty gives it back.
    pub fn set_editor_camera(&mut self, pose: &[f32]) {
        self.core.set_editor_camera(pose)
    }

    /// The drawn objects at the last frame with their editor keys, and the placement grid.
    pub fn editor_scene(&self) -> String {
        self.core.editor_scene()
    }

    /// [[id, instance, node]] in Chroma's order.
    pub fn editor_env_objects(&mut self) -> String {
        self.core.editor_env_objects()
    }

    pub fn editor_env_match(&mut self, id: &str, method: &str) -> String {
        self.core.editor_env_match(id, method)
    }

    /// `ray`: [origin x 3, direction x 3].
    pub fn editor_env_pick(&mut self, ray: &[f32], max: u32) -> String {
        self.core.editor_env_pick(ray, max)
    }

    /// `refs`: [instance, node] pairs.
    pub fn editor_env_boxes(&self, refs: &[u32]) -> String {
        self.core.editor_env_boxes(refs)
    }

    pub fn editor_env_node(&self, instance: u32, node: u32) -> Vec<f32> {
        self.core.editor_env_node(instance, node)
    }

    /// Per node [instance, node, local x 16].
    pub fn editor_env_hold(&mut self, items: &[f32]) {
        self.core.editor_env_hold(items)
    }

    pub fn editor_env_release(&mut self) {
        self.core.editor_env_release()
    }

    /// Per entry of the loaded enhancement: [[instance, node]] of what it moves.
    pub fn editor_env_entries(&self) -> String {
        self.core.editor_env_entries()
    }

    /// [beat length, ahead, behind]: objects laid by beat along the track; empty gives the game's jumps back.
    pub fn set_editor_track(&mut self, layout: &[f32]) {
        self.core.set_editor_track(layout)
    }

    /// [kind (0 red, 1 blue, 2 bomb), x, y, direction, angle_offset]; empty hides the ghost.
    pub fn set_editor_ghost(&mut self, ghost: &[f32]) {
        self.core.set_editor_ghost(ghost)
    }

    /// Show or hide the depth-tested 3D placement grid at the cut plane (0 = off, 1 = notes, 2 = walls).
    pub fn set_editor_grid(&mut self, mode: u8, min_col: i32, max_col: i32) {
        self.core.set_editor_grid(mode, min_col, max_col)
    }

    /// Render walls as wireframe outlines with a transparent wall-color fill.
    pub fn set_editor_wireframe_walls(&mut self, on: bool) {
        self.core.set_editor_wireframe_walls(on)
    }

    pub fn editor_light_elements(&self) -> String {
        self.core.editor_light_elements()
    }
}

/// The map editor's v3 light groups in 3D.
#[wasm_bindgen]
impl Player {
    /// `ray`: [origin x 3, direction x 3]; [[group, element, distance]] nearest first.
    pub fn editor_light_pick(&self, ray: &[f32], max: u32) -> String {
        self.core.editor_light_pick(ray, max)
    }

    /// [[group, element, world x 16, min x 3, max x 3]] of the groups' elements.
    pub fn editor_light_boxes(&self, groups: &[i32]) -> String {
        self.core.editor_light_boxes(groups)
    }
}
