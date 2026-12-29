use super::*;

impl VivifyRenderer {
    /// TransformController, ParentObject.
    pub fn set_tracks(&mut self, level: &bsr_game::Level, tf: &bsr_game::heck::TrackFrame, t: f32) {
        self.show.set_level_providers(t, level);
        self.update_spawn_leads(Some(&level.replay));
        let Some(heck) = level.heck.as_deref() else {
            return;
        };
        let key = heck as *const _ as usize;
        if self.track_ids.as_ref().is_none_or(|(k, _)| *k != key) {
            let ids: Vec<Vec<u32>> = self
                .show
                .prefabs
                .iter()
                .map(|p| {
                    p.tracks
                        .iter()
                        .filter_map(|n| heck.track_ids.get(n).copied())
                        .collect()
                })
                .collect();
            self.track_ids = Some((key, ids));
            self.show.level_heck = level.heck.clone();
        }
        let ids = &self.track_ids.as_ref().unwrap().1;
        let roots = &mut self.track_roots.1;
        roots.clear();
        roots.resize(self.show.prefabs.len(), None);
        let view = bsr_game::heck::noodle::FrameView { heck, frame: tf };
        for i in self.show.active_prefabs(tf.time) {
            let (Some(tracks), Some(inst)) = (ids.get(i), self.instances.get(i)) else {
                continue;
            };
            if tracks.is_empty() || inst.local.is_empty() {
                continue;
            }
            roots[i] = Some(bsr_game::vivify::prefab_root(
                &view,
                tracks,
                self.show.prefabs[i].time,
                inst.local[0],
            ));
        }
        self.track_roots.0 = tf.time;
    }

    pub(in crate::vivify) fn track_root_at(
        &self,
        ii: usize,
        t: f32,
    ) -> Option<(Mat4, (Vec3, Quat, Vec3))> {
        let heck = self.show.level_heck.as_deref()?;
        let tracks = self.track_ids.as_ref()?.1.get(ii)?;
        let (ev, inst) = (self.show.prefabs.get(ii)?, self.instances.get(ii)?);
        if tracks.is_empty() || inst.local.is_empty() || t < ev.time {
            return None;
        }
        let view = bsr_game::heck::noodle::AtTime {
            heck,
            t,
            providers: &self.show.providers.now,
        };
        Some(bsr_game::vivify::prefab_root(
            &view,
            tracks,
            ev.time,
            inst.local[0],
        ))
    }

    pub fn provider_values(&self) -> Vec<(String, [f32; 4])> {
        let keys = &self.show.heck.providers.keys;
        keys.iter()
            .zip(self.show.providers.now.values.iter())
            .map(|(k, v)| (k.text.clone(), *v))
            .collect()
    }
}
