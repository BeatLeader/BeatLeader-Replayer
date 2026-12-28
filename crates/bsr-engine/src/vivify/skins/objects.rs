use super::*;

impl ObjectSkins {
    /// NotePrefabManager.HandleNoteWasSpawned. The cutouts: the cube's and the arrow's.
    pub fn note(
        &self,
        level: &bsr_game::Level,
        n: &bsr_game::NoteState,
        color: [f32; 4],
        [cutout, arrow]: [[f32; 4]; 2],
        t: f32,
        out: &mut Vec<SkinnedObject>,
    ) -> bool {
        if self.main_culls(Self::track_names(level, n.note as usize), t) {
            return true;
        }
        let (prefabs, hide, _) = self.resolve(
            Self::note_slot(n),
            Self::track_names(level, n.note as usize),
            t,
        );
        if !prefabs.is_empty() {
            let start = level.notes.get(n.note as usize).map_or(t, |d| d.spawn_time);
            let mut mpb = vec![("_Color", color)];
            if !Self::cutout_unset(level, cutout[3]) {
                mpb.push(("_Cutout", [cutout[3], 0.0, 0.0, 0.0]));
                mpb.push(("_CutoutTexOffset", [cutout[0], cutout[1], cutout[2], 0.0]));
            }
            // NoteMaterialProperties: GameNoteControllers only, written once the arrow's _cutout
            // leaves 0
            let game_note = matches!(
                n.gameplay,
                bsr_game::GameplayType::Normal | bsr_game::GameplayType::BurstSliderHead
            );
            if game_note && arrow[3] != 0.0 {
                mpb.push(("_ArrowCutout", [arrow[3], 0.0, 0.0, 0.0]));
                mpb.push(("_ArrowCutoutTexOffset", [arrow[0], arrow[1], arrow[2], 0.0]));
            }
            for prefab in prefabs {
                out.push(SkinnedObject {
                    prefab,
                    parent: n.world,
                    mpb: mpb.clone(),
                    values: Vec::new(),
                    start,
                    follow: None,
                });
            }
        }
        hide
    }

    pub(in crate::vivify) fn custom_object_prefab(&self, k: usize) -> bool {
        let notes = self.custom_notes.iter().flat_map(|c| {
            c.notes
                .iter()
                .chain(&c.chains)
                .chain(&c.chain_dots)
                .chain([&c.bomb])
                .chain(c.debris.iter().flatten())
        });
        let walls = self.custom_walls.iter().flat_map(|c| [&c.core, &c.frame]);
        notes.chain(walls).any(|&p| p == Some(k))
    }

    /// CustomModels' InitNote + NoteVisuals; CustomNotes' SpawnThenParent.
    pub fn custom_note(
        &self,
        level: &bsr_game::Level,
        n: &bsr_game::NoteState,
        parent: Mat4,
        sides: [[f32; 4]; 2],
        out: &mut Vec<SkinnedObject>,
    ) -> bool {
        use bsr_game::GameplayType as G;
        let Some(c) = &self.custom_notes else {
            return false;
        };
        let side = usize::from(n.color == bsr_format::beatmap::ColorType::B);
        let (prefab, colored) = match n.gameplay {
            G::Normal => (
                c.notes[side + if n.cut_direction == 8 { 2 } else { 0 }],
                true,
            ),
            G::BurstSliderHead if n.cut_direction == 8 => {
                (c.chain_dots[side].or(c.chains[side]), true)
            }
            G::BurstSliderHead => (c.chains[side], true),
            G::BurstSliderElement => (c.chains[side + 2], true),
            G::Bomb => (c.bomb, false),
        };
        let Some(prefab) = prefab else { return false };
        let values = if colored {
            vec![("_Color", sides[side]), ("_OtherColor", sides[1 - side])]
        } else {
            Vec::new()
        };
        let start = level
            .notes
            .get(n.note as usize)
            .map_or(0.0, |d| d.spawn_time);
        out.push(SkinnedObject {
            prefab,
            parent,
            mpb: Vec::new(),
            values,
            start,
            follow: None,
        });
        true
    }

    /// CustomModels' DebrisVisuals.ShowDebris: the cut point pulled in past 0.04 m.
    pub fn custom_debris(
        &self,
        level: &bsr_game::Level,
        s: &bsr_game::objects::debris::DebrisState,
        parent: Mat4,
        sides: [[f32; 4]; 2],
        t: f32,
        out: &mut Vec<SkinnedObject>,
    ) -> bool {
        use bsr_game::GameplayType as G;
        let Some(c) = &self.custom_notes else {
            return false;
        };
        let group = match s.gameplay {
            G::Normal => 0,
            G::BurstSliderHead => 1,
            G::BurstSliderElement => 2,
            G::Bomb => return false,
        };
        let side = usize::from(s.color == bsr_format::beatmap::ColorType::B);
        let Some(prefab) = c.debris[group][side] else {
            return false;
        };
        let mut p = s.cut_point;
        let magnitude = p.length();
        if magnitude > 0.04 {
            p = p * 0.2 / magnitude.sqrt();
        }
        let n = s.cut_normal;
        let values = vec![
            ("_Color", sides[side]),
            ("_OtherColor", sides[1 - side]),
            ("_SlicePos", [p.x, p.y, p.z, 0.0]),
            ("_CutPlane", [n.x, n.y, n.z, 0.0]),
        ];
        let start = level
            .notes
            .get(s.note as usize)
            .map_or(t, |d| d.cut_at.min(t));
        out.push(SkinnedObject {
            prefab,
            parent,
            mpb: Vec::new(),
            values,
            start,
            follow: None,
        });
        true
    }

    /// DebrisPrefabManager.SpawnPrefab.
    pub fn debris(
        &self,
        level: &bsr_game::Level,
        s: &bsr_game::objects::debris::DebrisState,
        color: [f32; 4],
        t: f32,
        out: &mut Vec<SkinnedObject>,
    ) -> bool {
        use bsr_game::GameplayType as G;
        let slot = match s.gameplay {
            G::Normal => PrefabSlot::ColorNoteDebris,
            G::BurstSliderHead => PrefabSlot::BurstSliderDebris,
            G::BurstSliderElement => PrefabSlot::BurstSliderElementDebris,
            G::Bomb => return false,
        };
        let (prefabs, hide, _) = self.resolve(slot, Self::track_names(level, s.note as usize), t);
        if !prefabs.is_empty() {
            let start = level
                .notes
                .get(s.note as usize)
                .map_or(t, |d| d.cut_at.min(t));
            let o = s.cutout_offset;
            let mut mpb = vec![("_Color", color), ("_CutPlane", s.cut_plane.to_array())];
            if !Self::cutout_unset(level, s.cutout) {
                mpb.push(("_Cutout", [s.cutout, 0.0, 0.0, 0.0]));
                mpb.push(("_CutoutTexOffset", [o.x, o.y, o.z, 0.0]));
            }
            for prefab in prefabs {
                out.push(SkinnedObject {
                    prefab,
                    parent: s.world,
                    mpb: mpb.clone(),
                    values: Vec::new(),
                    start,
                    follow: None,
                });
            }
        }
        hide
    }

    /// CustomModels' InitWall.
    pub fn custom_wall(
        &self,
        level: &bsr_game::Level,
        w: &WallValues,
        scheme: [f32; 4],
        start: f32,
        out: &mut Vec<SkinnedObject>,
    ) {
        let Some(c) = &self.custom_walls else { return };
        let values = vec![("_Color", scheme), ("_OtherColor", [0.0, 0.0, 0.0, 1.0])];
        let cutout = |offset: [f32; 4]| {
            if Self::cutout_unset(level, w.cutout) {
                Vec::new()
            } else {
                vec![
                    ("_Cutout", [w.cutout, 0.0, 0.0, 0.0]),
                    ("_CutoutTexOffset", [offset[0], offset[1], offset[2], 0.0]),
                ]
            }
        };
        if let Some(prefab) = c.core {
            let size = Vec3::from(w.core_dims);
            let scale = size - Vec3::splat(WALL_CORE_OFFSET);
            let parent = w.world
                * Mat4::from_scale_rotation_translation(
                    scale,
                    Quat::IDENTITY,
                    Vec3::new(0.0, size.y * 0.5, size.z * 0.5),
                );
            let mut mpb = vec![
                ("_Color", w.color),
                ("_AddColor", w.add),
                ("_UVScale", [scale.x, scale.y, scale.z, 0.0]),
                ("_UVManualOffset", [w.uv_offset, 0.0, 0.0, 0.0]),
                ("_TintColor", w.tint),
            ];
            mpb.extend(cutout(w.core_offset));
            out.push(SkinnedObject {
                prefab,
                parent,
                mpb,
                values: values.clone(),
                start,
                follow: None,
            });
        }
        if let Some(prefab) = c.frame.filter(|_| w.frame_active) {
            let half = Vec3::from(w.frame_dims) * 0.5;
            let parent = w.world
                * Mat4::from_scale_rotation_translation(
                    half,
                    Quat::IDENTITY,
                    Vec3::new(0.0, half.y, half.z),
                );
            let mut mpb = vec![
                ("_Color", w.color),
                ("_SizeParams", [half.x, half.y, half.z, WALL_FRAME_EDGE]),
            ];
            mpb.extend(cutout(w.frame_offset));
            out.push(SkinnedObject {
                prefab,
                parent,
                mpb,
                values,
                start,
                follow: None,
            });
        }
    }

    /// SaberPrefabManager.
    /// `offset`: the model's transform below the saber's.
    #[allow(clippy::too_many_arguments)]
    pub fn saber(
        &self,
        hand: usize,
        saber: Mat4,
        offset: Mat4,
        color: [f32; 4],
        other: [f32; 4],
        t: f32,
        out: &mut Vec<SkinnedObject>,
    ) -> bool {
        let slot = if hand == 0 {
            PrefabSlot::SaberA
        } else {
            PrefabSlot::SaberB
        };
        let (prefabs, hide, at) = self.resolve(slot, std::iter::once(""), t);
        for prefab in prefabs {
            let (mpb, values) = if self.custom {
                (Vec::new(), vec![("_Color", color), ("_OtherColor", other)])
            } else {
                (vec![("_Color", color)], Vec::new())
            };
            out.push(SkinnedObject {
                prefab,
                parent: saber * offset,
                mpb,
                values,
                start: at,
                follow: Some((hand, offset)),
            });
        }
        hide
    }

    /// Map-owned visuals win over a viewer's replacement of the default model, including additive
    /// assignments.
    pub fn owns_saber(&self, hand: usize, t: f32) -> bool {
        let (prefabs, hide, _) = self.resolve(
            if hand == 0 {
                PrefabSlot::SaberA
            } else {
                PrefabSlot::SaberB
            },
            std::iter::once(""),
            t,
        );
        hide || !prefabs.is_empty()
    }

    pub fn owns_trail(&self, hand: usize, t: f32) -> bool {
        let (materials, hide) = self.trails(hand, t);
        hide || !materials.is_empty()
    }

    pub fn hides_saber(&self, hand: usize, t: f32) -> bool {
        self.resolve(
            if hand == 0 {
                PrefabSlot::SaberA
            } else {
                PrefabSlot::SaberB
            },
            std::iter::once(""),
            t,
        )
        .1
    }
}
