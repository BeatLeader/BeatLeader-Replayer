use std::collections::BTreeMap;

use super::builder::{push_unique, Builder};
use super::materials::SpriteBlock;
use crate::assets::{Prefab, PrefabNode, SpriteData, SpriteDrawMode};
use crate::pack::{srgb_to_linear, AnimTarget, MeshRef, Node, Renderer, SpriteFrame};
use crate::{class, ObjRef, Value};

pub(super) type SpriteMeshKey = (ObjRef, SpriteDrawMode, [u32; 2], [u32; 4], [bool; 2]);

struct SpriteParts {
    sprite: ObjRef,
    mode: SpriteDrawMode,
    size: [f32; 2],
    color: [f32; 4],
    flip: [bool; 2],
    materials: Vec<Option<ObjRef>>,
    enabled: bool,
    cast_shadows: i64,
    receive_shadows: bool,
    sorting_order: i16,
}

impl<'a> Builder<'a> {
    fn sprite_mesh(
        &mut self,
        sprite: ObjRef,
        mode: SpriteDrawMode,
        size: [f32; 2],
        color: [f32; 4],
        flip: [bool; 2],
    ) -> Result<(usize, ObjRef), String> {
        let key = (
            sprite,
            mode,
            size.map(f32::to_bits),
            color.map(f32::to_bits),
            flip,
        );
        if let Some(&built) = self.sprite_meshes.get(&key) {
            return Ok(built);
        }
        let data = SpriteData::load(self.win, sprite).map_err(|e| e.to_string())?;
        let Some(texture) = data.texture.filter(|_| data.pixels_per_unit > 0.0) else {
            return Err(format!("sprite {:?}: no texture", data.name));
        };
        let mut mesh = data.draw_mesh(mode, size, color);
        // flipX / flipY mirror the vertices on the CPU (TransformVertices flags); the winding is kept
        let sign = flip.map(|f| if f { -1.0 } else { 1.0 });
        for p in &mut mesh.positions {
            p[0] *= sign[0];
            p[1] *= sign[1];
        }
        let built = (self.push_mesh(&mesh), texture);
        self.sprite_meshes.insert(key, built);
        Ok(built)
    }

    fn sprite_parts(&mut self, name: &str, cref: ObjRef) -> Option<SpriteParts> {
        let sr = self.win.read(cref).ok()?;
        let sprite = sr
            .get("m_Sprite")
            .and_then(|p| self.win.resolve(cref.0, p))?;
        let Some(mode) = SpriteDrawMode::from_serialized(
            sr.int("m_DrawMode"),
            sr.int("m_SpriteTileMode"),
            sr.float("m_AdaptiveModeThreshold"),
        ) else {
            self.out.log.push(format!(
                "sprite renderer {name:?}: draw mode {} not drawn",
                sr.int("m_DrawMode")
            ));
            return None;
        };
        let c = sr.get("m_Color").map_or([1.0; 4], |c| c.color());
        Some(SpriteParts {
            sprite,
            mode,
            size: sr
                .get("m_Size")
                .map_or([1.0; 2], |s| [s.float("x"), s.float("y")]),
            color: [
                srgb_to_linear(c[0]),
                srgb_to_linear(c[1]),
                srgb_to_linear(c[2]),
                c[3],
            ],
            flip: [sr.int("m_FlipX") != 0, sr.int("m_FlipY") != 0],
            materials: sr
                .array("m_Materials")
                .iter()
                .map(|m| self.win.resolve(cref.0, m))
                .collect(),
            enabled: sr.int("m_Enabled") != 0,
            cast_shadows: sr.int("m_CastShadows"),
            receive_shadows: sr.int("m_ReceiveShadows") != 0,
            sorting_order: sr.int("m_SortingOrder") as i16,
        })
    }

    fn sprite_frame(
        &mut self,
        parts: &SpriteParts,
        sprite: ObjRef,
    ) -> Result<(usize, Vec<Option<usize>>), String> {
        let (mesh, texture) =
            self.sprite_mesh(sprite, parts.mode, parts.size, parts.color, parts.flip)?;
        let block = SpriteBlock {
            texture: Some(texture),
        };
        let materials = parts
            .materials
            .iter()
            .map(|m| m.and_then(|m| self.sprite_material(m, block)))
            .collect();
        Ok((mesh, materials))
    }

    /// m_Color reaches the shader as vertex color, rgb linearised.
    pub(super) fn sprite_renderers(&mut self, node: &PrefabNode, renderers: &mut Vec<Renderer>) {
        for &(cid, cref) in &node.components {
            if cid != class::SPRITE_RENDERER {
                continue;
            }
            let Some(parts) = self.sprite_parts(&node.name, cref) else {
                continue;
            };
            let (mesh, materials) = match self.sprite_frame(&parts, parts.sprite) {
                Ok(built) => built,
                Err(e) => {
                    self.out
                        .log
                        .push(format!("sprite renderer {:?}: {e}", node.name));
                    continue;
                }
            };
            renderers.push(Renderer {
                mesh: Some(MeshRef::Bundle(mesh)),
                materials,
                kind: "sprite".into(),
                enabled: parts.enabled,
                skinned: None,
                cast_shadows: parts.cast_shadows,
                receive_shadows: parts.receive_shadows,
                sorting_order: parts.sorting_order,
                canvas: None,
                graphic: None,
                frames: Vec::new(),
                trail: None,
            });
        }
    }

    /// UVModule::PrepareForRender: each sprite's textureRect over its texture's size; sprites on
    /// another texture than the first make every frame the first's.
    pub(super) fn particle_sprite_sheet(
        &mut self,
        name: &str,
        ps: &Value,
        ps_ref: ObjRef,
        tag: &mut serde_json::Value,
    ) -> Option<ObjRef> {
        let uv = &tag["modules"]["UVModule"];
        if uv["enabled"].as_bool() == Some(false) || uv["mode"].as_i64() != Some(1) {
            return None;
        }
        let sprites: Vec<Option<ObjRef>> = ps
            .get("UVModule")
            .map(|m| m.array("sprites"))
            .unwrap_or(&[])
            .iter()
            .map(|s| s.get("sprite").and_then(|p| self.win.resolve(ps_ref.0, p)))
            .collect();
        let mut texture = None;
        let mut first_width = None;
        let mut same_texture = true;
        let mut rects: Vec<[f32; 4]> = Vec::new();
        let mut unported = false;
        for sprite in sprites.into_iter().flatten() {
            let Ok(data) = SpriteData::load(self.win, sprite) else {
                continue;
            };
            let Some(t) = data.texture else {
                same_texture = false;
                continue;
            };
            let downscale = self
                .win
                .read(sprite)
                .ok()
                .and_then(|v| v.get("m_RD").map(|rd| rd.float("downscaleMultiplier")))
                .filter(|&d| d > 0.0)
                .unwrap_or(1.0);
            let [x, y, w, h] = data.texture_rect.map(|v| v * downscale);
            let [tw, th] = data.texture_size;
            let first_w = *first_width.get_or_insert(w);
            unported |= data.pivot != [0.5, 0.5] || w != first_w || h != first_w;
            match texture {
                None => texture = Some(t),
                Some(first) if first != t => same_texture = false,
                Some(_) => {}
            }
            rects.push([x / tw, y / th, (x + w) / tw, (y + h) / th]);
        }
        if !same_texture && rects.len() > 1 {
            let first = rects[0];
            rects.fill(first);
        }
        if unported {
            push_unique(
                &mut self.out.log,
                format!("particle system {name:?}: sprite-mode pivots and sizes not drawn"),
            );
        }
        tag["modules"]["UVModule"]["spriteRects"] = serde_json::json!(rects);
        texture
    }

    fn sprite_id(&mut self, sprite: ObjRef) -> u32 {
        let next = self.sprite_ids.len() as u32;
        *self.sprite_ids.entry(sprite).or_insert(next)
    }

    fn animated_renderer_sprites(
        &mut self,
        pf: &Prefab,
        nodes: &[Node],
    ) -> BTreeMap<usize, Vec<(usize, usize, ObjRef)>> {
        let mut out: BTreeMap<usize, Vec<(usize, usize, ObjRef)>> = BTreeMap::new();
        for animator in nodes.iter().filter_map(|n| n.animator.as_ref()) {
            let Some(c) = animator.controller else {
                continue;
            };
            let clips: Vec<usize> = self.out.controllers[c]
                .layers
                .iter()
                .flat_map(|l| l.states.iter().filter_map(|s| s.clip))
                .collect();
            for ci in clips {
                let Some(sprites) = self.clip_sprites.get(&ci).cloned() else {
                    continue;
                };
                let paths: Vec<u32> = self.out.clips[ci]
                    .curves
                    .iter()
                    .filter(|c| c.target == AnimTarget::RendererSprite)
                    .map(|c| c.path)
                    .collect();
                for path in paths {
                    let Some(&(_, ni)) = animator.paths.iter().find(|(h, _)| *h == path) else {
                        continue;
                    };
                    if !nodes[ni].renderers.iter().any(|r| r.kind == "sprite") {
                        push_unique(
                            &mut self.out.log,
                            format!(
                                "clip {:?}: m_Sprite curve on {:?} (no drawn SpriteRenderer): no effect",
                                self.out.clips[ci].name, pf.nodes[ni].name
                            ),
                        );
                        continue;
                    }
                    let list = out.entry(ni).or_default();
                    for (k, s) in sprites.iter().enumerate() {
                        if let Some(s) = *s {
                            if !list.contains(&(ci, k, s)) {
                                list.push((ci, k, s));
                            }
                        }
                    }
                }
            }
        }
        out
    }

    pub(super) fn sprite_frames(&mut self, pf: &Prefab, nodes: &mut [Node]) {
        let animated = self.animated_renderer_sprites(pf, nodes);
        for (ni, shown) in animated {
            let Some(&(_, cref)) = pf.nodes[ni]
                .components
                .iter()
                .find(|(c, _)| *c == class::SPRITE_RENDERER)
            else {
                continue;
            };
            let Some(ri) = nodes[ni].renderers.iter().position(|r| r.kind == "sprite") else {
                continue;
            };
            let Some(parts) = self.sprite_parts(&pf.nodes[ni].name, cref) else {
                continue;
            };
            let own = &nodes[ni].renderers[ri];
            let Some(MeshRef::Bundle(own_mesh)) = own.mesh else {
                continue;
            };
            let mut frames = vec![SpriteFrame {
                sprite: self.sprite_id(parts.sprite),
                mesh: own_mesh,
                materials: own.materials.clone(),
            }];
            for (ci, key, sprite) in shown {
                let id = self.sprite_id(sprite);
                self.out.clips[ci].frames[key] = Some(id);
                if frames.iter().any(|f| f.sprite == id) {
                    continue;
                }
                match self.sprite_frame(&parts, sprite) {
                    Ok((mesh, materials)) => frames.push(SpriteFrame {
                        sprite: id,
                        mesh,
                        materials,
                    }),
                    Err(e) => push_unique(
                        &mut self.out.log,
                        format!(
                            "sprite renderer {:?}: animated sprite: {e}",
                            pf.nodes[ni].name
                        ),
                    ),
                }
            }
            nodes[ni].renderers[ri].frames = frames;
        }
    }
}
