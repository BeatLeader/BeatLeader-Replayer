use super::*;

impl ObjectSkins {
    /// A camera without culling or with a blacklist would draw the whole scene: not drawn.
    pub fn layer_cameras(&self, tracks: &[&str], t: f32) -> u32 {
        let mut bits = 0u32;
        for (k, c) in self.cameras.iter().enumerate() {
            if c.time > t || c.destroyed.is_some_and(|d| t >= d) {
                continue;
            }
            if let Some(cull) = self
                .show
                .camera_props_at(&c.id, t, Some(&c.props))
                .culling
                .flatten()
            {
                if cull.whitelist && tracks.iter().any(|tr| cull.tracks.iter().any(|x| x == tr)) {
                    bits |= 1 << k;
                }
            }
        }
        bits
    }

    pub fn note_layers(&self, level: &bsr_game::Level, n: &bsr_game::NoteState, t: f32) -> u32 {
        if self.cameras.is_empty() {
            return 0;
        }
        let tracks: Vec<&str> = Self::track_names(level, n.note as usize).collect();
        let bits = self.layer_cameras(&tracks, t);
        if bits == 0
            || self
                .resolve(Self::note_slot(n), tracks.iter().copied(), t)
                .1
        {
            return 0;
        }
        bits
    }

    pub(super) fn note_slot(n: &bsr_game::NoteState) -> PrefabSlot {
        use bsr_game::GameplayType as G;
        match n.gameplay {
            G::Normal if n.cut_direction == 8 => PrefabSlot::AnyDirectionNote,
            G::Normal => PrefabSlot::ColorNote,
            G::Bomb => PrefabSlot::BombNote,
            G::BurstSliderHead => PrefabSlot::BurstSlider,
            G::BurstSliderElement => PrefabSlot::BurstSliderElement,
        }
    }

    pub fn main_culls<'a>(&self, mut tracks: impl Iterator<Item = &'a str>, t: f32) -> bool {
        if self.show.camera_props.is_empty() {
            return false;
        }
        match self
            .show
            .camera_props_at("_Main", t, None)
            .culling
            .flatten()
        {
            Some(c) => {
                let on = tracks.any(|tr| c.tracks.iter().any(|x| x == tr));
                on != c.whitelist
            }
            None => false,
        }
    }

    /// Vivify's trail lists then decide, not the viewer's settings.
    pub fn sets_trails(&self) -> bool {
        self.keyed
            .keys()
            .any(|(s, _)| matches!(s, PrefabSlot::TrailA | PrefabSlot::TrailB))
    }

    pub fn overrides(&self) -> (bool, bool, bool) {
        let drawn = |slots: &[PrefabSlot]| {
            self.show.assigns.iter().any(|a| {
                slots.contains(&a.slot)
                    && a.asset.as_ref().is_some_and(|p| self.index.contains_key(p))
            })
        };
        let notes = [
            PrefabSlot::ColorNote,
            PrefabSlot::AnyDirectionNote,
            PrefabSlot::BombNote,
            PrefabSlot::BurstSlider,
            PrefabSlot::BurstSliderElement,
        ];
        (
            self.sets_trails(),
            drawn(&[PrefabSlot::SaberA, PrefabSlot::SaberB]),
            drawn(&notes),
        )
    }

    /// SaberTrailHijacker.
    pub fn trails(
        &self,
        hand: usize,
        t: f32,
    ) -> (
        Vec<(usize, bsr_game::objects::saber_trail::TrailParams)>,
        bool,
    ) {
        let slot = if hand == 0 {
            PrefabSlot::TrailA
        } else {
            PrefabSlot::TrailB
        };
        let Some(list) = self.keyed.get(&(slot, String::new())) else {
            return (Vec::new(), false);
        };
        // PrefabList: {null} from the start, Single clears, the pool joins the set
        let mut set: Vec<Option<&str>> = vec![None];
        for &i in list {
            let a = &self.show.assigns[i];
            if a.time > t {
                break;
            }
            if a.single {
                set.clear();
            }
            let pool = a
                .asset
                .as_deref()
                .filter(|n| self.trail_materials.contains_key(*n));
            if !set.contains(&pool) {
                set.push(pool);
            }
        }
        let hide = !set.contains(&None);
        let out = set
            .into_iter()
            .flatten()
            .map(|asset| {
                let p = self.show.trail_props(slot, asset, t).cloned().unwrap_or(
                    bsr_game::vivify::TrailProps {
                        top: [0.0, 0.0, 1.0],
                        bottom: [0.0; 3],
                        duration: 0.4,
                        sampling_frequency: 50,
                        granularity: 60,
                    },
                );
                let params = bsr_game::objects::saber_trail::TrailParams {
                    duration: p.duration,
                    sampling_frequency: p.sampling_frequency as f32,
                    granularity: p.granularity.max(0) as usize,
                    white_section: 0.1,
                    bottom: Vec3::new(0.0, 0.0, p.bottom[2]),
                    top: Vec3::new(0.0, 0.0, p.top[2]),
                };
                (self.trail_materials[asset], params)
            })
            .collect();
        (out, hide)
    }

    pub(in crate::vivify) fn resolve<'a>(
        &self,
        slot: PrefabSlot,
        tracks: impl Iterator<Item = &'a str>,
        t: f32,
    ) -> (Vec<usize>, bool, f32) {
        let (mut out, mut hide, mut at) = (Vec::new(), false, 0.0f32);
        for track in tracks {
            let Some(list) = self.keyed.get(&(slot, track.to_string())) else {
                continue;
            };
            // PrefabDictionary.AddPrefabPool / PrefabList.AddPool: {null} at the first assignment
            // (the lists from the start), Single clears, then the pool joins the set
            let mut set: Vec<Option<&str>> = vec![None];
            let mut touched = slot.is_list();
            for &i in list {
                let a = &self.show.assigns[i];
                if a.time > t {
                    break;
                }
                touched = true;
                at = at.max(a.time);
                if a.single {
                    set.clear();
                }
                // GetGameObjectPrefabPool: an asset the bundle lacks is the null pool
                let pool = a.asset.as_deref().filter(|n| self.index.contains_key(*n));
                if !set.contains(&pool) {
                    set.push(pool);
                }
            }
            if !touched || set.is_empty() {
                continue;
            }
            let mut has_null = false;
            for p in set {
                match p.and_then(|n| self.index.get(n)) {
                    Some(&k) if !out.contains(&k) => out.push(k),
                    Some(_) => {}
                    None => has_null = true,
                }
            }
            if !has_null {
                hide = true;
            }
        }
        (out, hide, at)
    }

    /// Noodle's patches skip a SetCutout equal to the current value (0 from creation).
    pub(super) fn cutout_unset(level: &bsr_game::Level, cutout: f32) -> bool {
        level.mods.noodle && cutout.abs() < 1e-6
    }

    pub(super) fn track_names<'a>(
        level: &'a bsr_game::Level,
        note: usize,
    ) -> impl Iterator<Item = &'a str> + 'a {
        let ids = level
            .notes
            .get(note)
            .map_or(&[][..], |n| n.overrides.tracks());
        ids.iter().filter_map(move |&id| {
            level
                .heck
                .as_ref()
                .and_then(|h| h.tracks.get(id as usize))
                .map(|t| t.name.as_str())
        })
    }
}
