use super::*;

/// BeatmapFloorLightTilesGrid's node anchors the grid and gates the effect.
pub(super) struct FloorTileRig {
    pub(super) grid_node: u32,
    pub(super) params: bsr_game::objects::floor_tiles::FloorTileParams,
    /// The prefab root's rotation · scale, then the quad's / bloom light's local matrix under the
    /// root.
    pub(super) quad: Mat4,
    pub(super) bloom: Mat4,
    pub(super) first_slot: u32,
    pub(super) bloom_node: Option<u32>,
    pub(super) tubes: (u32, u32),
    pub(super) lit: u32,
}

impl EnvScene {
    /// BeatmapFloorLightTilesGrid, the FloorLightTile prefab.
    pub(super) fn build_floor_tiles(
        &mut self,
        draw_data: &mut Vec<DrawData>,
        base_props: &mut Vec<([f32; 4], [f32; 4], f32, f32)>,
        main: &mut Vec<Draw>,
        mirror: &mut Vec<Draw>,
    ) -> Option<FloorTileRig> {
        let grid_node = self
            .extras
            .iter()
            .position(|e| e["floorLightTiles"].is_object())? as u32;
        let tag = &self.extras[grid_node as usize]["floorLightTiles"];
        let f = |v: &Value, d: f32| v.as_f64().map_or(d, |x| x as f32);
        let params = bsr_game::objects::floor_tiles::FloorTileParams {
            rows: tag["rows"].as_u64().unwrap_or(10) as u32,
            tile_width: f(&tag["tileWidth"], 1.0),
            tile_height: f(&tag["tileHeight"], 1.0),
            stay_on_tile: f(&tag["stayOnTileDuration"], 0.1),
        };
        let prefab_id = tag["tilePrefab"].as_i64()?;
        let prefab = self.extras.iter().position(|e| {
            e["floorLightTile"].is_object() && e["goId"].as_i64() == Some(prefab_id)
        })? as u32;
        let pt = self.extras[prefab as usize]["floorLightTile"].clone();
        if pt["colorProperty"].as_str() != Some("_Color") {
            log::warn!(
                "floor tiles: color property {:?} not ported",
                pt["colorProperty"]
            );
            return None;
        }
        let find = |s: &EnvScene, id: i64| -> Option<(u32, Mat4)> {
            let mut stack = vec![(prefab, Mat4::IDENTITY)];
            while let Some((n, m)) = stack.pop() {
                if n != prefab && s.extras[n as usize]["goId"].as_i64() == Some(id) {
                    return Some((n, m));
                }
                for &c in &s.nodes[n as usize].children {
                    stack.push((c, m * s.nodes[c as usize].rest));
                }
            }
            None
        };
        let (color_node, color_local) = find(self, pt["colorNode"].as_i64()?)?;
        let mut quad = None;
        let mut stack = vec![(color_node, color_local)];
        while let Some((n, m)) = stack.pop() {
            if self.nodes[n as usize].mesh.is_some() {
                quad = Some((n, m));
                break;
            }
            for &c in self.nodes[n as usize].children.iter().rev() {
                stack.push((c, m * self.nodes[c as usize].rest));
            }
        }
        let (quad_node, quad_local) = quad?;
        let bloom = pt["bloomNode"]
            .as_i64()
            .and_then(|id| find(self, id))
            .filter(|b| {
                self.extras[b.0 as usize]["class"].as_str() == Some("TubeBloomPrePassLight")
            });
        let bloom_local = bloom.map_or(Mat4::IDENTITY, |b| b.1);
        // the pool spawns the tiles under the scene root: the prefab root's own rotation and scale
        let (scale, rotation, _) = self.nodes[prefab as usize]
            .rest
            .to_scale_rotation_translation();
        let root = Mat4::from_scale_rotation_translation(scale, rotation, Vec3::ZERO);
        let first_slot = draw_data.len() as u32;
        for _ in 0..FLOOR_TILE_SLOTS {
            let mut dd = DrawData::zeroed();
            dd.extra[1] = PROP_COLOR;
            base_props.push((dd.color, dd.color2, dd.extra[1], dd.extra[2]));
            draw_data.push(dd);
        }
        let reflected = self
            .mirror_quality
            .reflects(self.nodes[prefab as usize].layer);
        let layer = self.nodes[prefab as usize].layer.min(31) as u8;
        let prims = self.prims[self.nodes[quad_node as usize].mesh? as usize].clone();
        for (mi, first_index, index_count, base_vertex, _) in prims {
            let Some(res) = &self.materials[mi as usize] else {
                continue;
            };
            let (family, defines, state, queue, group) = (
                res.family,
                res.fm.defines.clone(),
                res.fm.state,
                res.queue,
                res.group,
            );
            let d = |pipeline| Draw {
                pipeline,
                material: group,
                queue,
                first_index,
                index_count,
                base_vertex,
                instance: first_slot,
                count: FLOOR_TILE_SLOTS,
                center: Vec3::ZERO,
                rank: (0, 0),
                indirect: None,
                layer,
            };
            main.push(d(self.pipeline_id(family, &defines, state, PassKind::Main)));
            if reflected {
                mirror.push(d(self.pipeline_id(
                    family,
                    &defines,
                    state,
                    PassKind::Mirror,
                )));
            }
        }
        Some(FloorTileRig {
            grid_node,
            params,
            quad: root * quad_local,
            bloom: root * bloom_local,
            first_slot,
            bloom_node: bloom.map(|b| b.0),
            tubes: (0, 0),
            lit: 0,
        })
    }

    pub fn floor_tile_params(&self) -> Option<bsr_game::objects::floor_tiles::FloorTileParams> {
        self.floor_tiles.as_ref().map(|t| t.params)
    }

    /// (line, row, gamma color) while the grid's GameObject is active; the slots past them go dark.
    pub fn write_floor_tiles(&mut self, queue: &wgpu::Queue, tiles: &[(u32, u32, [f32; 4])]) {
        let Some((grid_node, params, first_slot, tubes, quad_m, bloom_m, prev_lit)) =
            self.floor_tiles.as_ref().map(|r| {
                (
                    r.grid_node,
                    r.params,
                    r.first_slot,
                    r.tubes,
                    r.quad,
                    r.bloom,
                    r.lit,
                )
            })
        else {
            return;
        };
        let active = self.node_active(grid_node) && !self.part_is_hidden("floor-tiles");
        let lit = if active {
            (tiles.len() as u32).min(FLOOR_TILE_SLOTS)
        } else {
            0
        };
        let end = lit.max(prev_lit);
        if end == 0 {
            return;
        }
        // BeatmapFloorLightTilesGrid.Start: the grid's position less half the lanes' width
        let p = self
            .node_world(grid_node)
            .map_or(Vec3::ZERO, |w| w.transform_point3(Vec3::ZERO));
        let anchor = p - Vec3::new(
            params.tile_width * (bsr_game::objects::floor_tiles::NOTE_LINES as f32 * 0.5 - 0.5),
            0.0,
            0.0,
        );
        for k in 0..end {
            let slot = (first_slot + k) as usize;
            let tile = tiles.get(k as usize).filter(|_| k < lit);
            let d = &mut self.draw_data[slot];
            let at = tile.map(|&(line, row, _)| {
                Mat4::from_translation(
                    anchor
                        + Vec3::new(
                            params.tile_width * line as f32,
                            0.0,
                            params.tile_height * row as f32,
                        ),
                )
            });
            match (tile, at) {
                (Some(&(_, _, c)), Some(t)) => {
                    let w = t * quad_m;
                    d.world = w.to_cols_array_2d();
                    d.normal = w.inverse().transpose().to_cols_array_2d();
                    // MaterialPropertyBlockColorSetter.SetColor (no alpha multiply)
                    d.color = linear4(c);
                    d.extra[0] = 1.0;
                }
                _ => d.extra[0] = 0.0,
            }
            if k < tubes.1 {
                let ts = (tubes.0 + k) as usize;
                self.tube_dyn[ts] = match (tile, at) {
                    (Some(&(_, _, c)), Some(t)) => TubeDyn {
                        world: (t * bloom_m).to_cols_array_2d(),
                        color: c,
                        dyn_: [1.0, 1.0, 1.0, (PART_LINE | PART_BODY) as f32],
                        ovr: self.tube_statics[ts].default_ovr(),
                        coll: [0.0; 4],
                    },
                    _ => TubeDyn::zeroed(),
                };
            }
        }
        let size = std::mem::size_of::<DrawData>();
        queue.write_buffer(
            &self.draw_buffer,
            (first_slot as usize * size) as u64,
            bytemuck::cast_slice(&self.draw_data[first_slot as usize..(first_slot + end) as usize]),
        );
        let n = end.min(tubes.1);
        if n > 0 {
            let size = std::mem::size_of::<TubeDyn>();
            queue.write_buffer(
                &self.tube_dyn_buffer,
                (tubes.0 as usize * size) as u64,
                bytemuck::cast_slice(&self.tube_dyn[tubes.0 as usize..(tubes.0 + n) as usize]),
            );
        }
        if let Some(r) = &mut self.floor_tiles {
            r.lit = lit;
        }
    }

    /// (world matrix, gamma color); the slots past them go dark.
    pub fn write_beat_lines(&mut self, queue: &wgpu::Queue, lights: &[(Mat4, [f32; 4])]) {
        let (first, count) = self.beat_line_slots;
        let lights = if self.part_is_hidden("beat-lines") {
            &[][..]
        } else {
            lights
        };
        let lit = (lights.len() as u32).min(count);
        if lit < lights.len() as u32 {
            log::warn!("beat lines: {} live, {count} light slots", lights.len());
        }
        let end = lit.max(self.beat_lines_lit);
        if end == 0 {
            return;
        }
        for k in 0..end {
            let slot = (first + k) as usize;
            self.tube_dyn[slot] = match lights.get(k as usize) {
                Some((w, c)) if k < lit => TubeDyn {
                    world: w.to_cols_array_2d(),
                    color: *c,
                    dyn_: [1.0, 1.0, 1.0, (PART_LINE | PART_BODY) as f32],
                    ovr: self.tube_statics[slot].default_ovr(),
                    coll: [0.0; 4],
                },
                _ => TubeDyn::zeroed(),
            };
        }
        let size = std::mem::size_of::<TubeDyn>();
        let range = &self.tube_dyn[first as usize..(first + end) as usize];
        queue.write_buffer(
            &self.tube_dyn_buffer,
            (first as usize * size) as u64,
            bytemuck::cast_slice(range),
        );
        self.beat_lines_lit = lit;
    }

    /// (effect root, gamma color); the slots past them go dark.
    pub fn write_beat_effects(&mut self, queue: &wgpu::Queue, lights: &[(Mat4, [f32; 4])]) {
        let (first, count) = self.beat_effect_slots;
        let lit = (lights.len() as u32).min(count);
        if lit < lights.len() as u32 {
            log::warn!("beat effects: {} live, {count} light slots", lights.len());
        }
        let end = lit.max(self.beat_effects_lit);
        if end == 0 {
            return;
        }
        for k in 0..end {
            let ovr = self
                .tube_statics
                .get((first + k) as usize)
                .map_or([1.0; 4], TubeStatic::default_ovr);
            self.tube_dyn[(first + k) as usize] = match lights.get(k as usize) {
                Some((w, c)) if k < lit => TubeDyn {
                    world: w.to_cols_array_2d(),
                    color: *c,
                    dyn_: [1.0, 1.0, 1.0, PART_LINE as f32],
                    ovr,
                    coll: [0.0; 4],
                },
                _ => TubeDyn::zeroed(),
            };
        }
        let size = std::mem::size_of::<TubeDyn>();
        let range = &self.tube_dyn[first as usize..(first + end) as usize];
        queue.write_buffer(
            &self.tube_dyn_buffer,
            (first as usize * size) as u64,
            bytemuck::cast_slice(range),
        );
        self.beat_effects_lit = lit;
    }
}
