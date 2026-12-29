use std::collections::HashMap;

use super::builder::Builder;
use super::components::{camera, light, probe};
use crate::assets::text::Font;
use crate::assets::{MaterialData, MeshData, Prefab, RendererKind};
use crate::pack::{Animator, Graphic, MeshRef, Node, Renderer};
use crate::{class, pack, AssetBundle, ObjRef, Value};

pub(super) struct TextMesh {
    pub mesh: usize,
    /// the text's, then its fallback fonts'
    pub materials: Vec<Option<ObjRef>>,
    /// none when rich text colours some characters
    pub graphic: Option<Graphic>,
}

fn load_font(
    win: &AssetBundle,
    cache: &mut HashMap<ObjRef, Result<Font, String>>,
    r: ObjRef,
) -> Result<Font, String> {
    cache.entry(r).or_insert_with(|| Font::load(win, r)).clone()
}

impl<'a> Builder<'a> {
    fn video(&mut self, r: ObjRef) -> Option<usize> {
        if let Some(i) = self.video_index.get(&r) {
            return *i;
        }
        let result = match self.win.read(r) {
            Ok(c) => {
                let res = c.get("m_ExternalResources");
                let source = res.map_or("", |s| s.string("m_Source")).to_string();
                let (offset, size) = res.map_or((0, 0), |s| {
                    (
                        s.int("m_Offset").max(0) as u64,
                        s.int("m_Size").max(0) as u64,
                    )
                });
                let path = c.string("m_OriginalPath");
                let container = path
                    .rsplit_once('.')
                    .map_or("", |(_, e)| e)
                    .to_ascii_lowercase();
                if size == 0 || source.is_empty() {
                    self.out
                        .log
                        .push(format!("video {:?}: no data", c.string("m_Name")));
                    None
                } else {
                    self.out.videos.push(crate::pack::VideoClip {
                        name: c.string("m_Name").to_string(),
                        data: Default::default(),
                        container,
                        width: c.int("Width").max(0) as u32,
                        height: c.int("Height").max(0) as u32,
                        frame_rate: c.get("m_FrameRate").map_or(0.0, |v| v.as_f64()),
                        frame_count: c.int("m_FrameCount").max(0) as u64,
                        srgb: c.int("m_sRGB") != 0,
                    });
                    let i = self.out.videos.len() - 1;
                    self.video_streams.push((i, source, offset, size));
                    Some(i)
                }
            }
            Err(e) => {
                self.out.log.push(format!("video {r:?}: {e}"));
                None
            }
        };
        self.video_index.insert(r, result);
        result
    }

    pub(super) fn script_class(&mut self, mb: &Value, file: usize) -> String {
        let script = mb.get("m_Script").and_then(|p| self.win.resolve(file, p));
        self.script_name(script)
    }

    pub(super) fn script_name(&mut self, script: Option<ObjRef>) -> String {
        let Some(r) = script else {
            return String::new();
        };
        if let Some(s) = self.scripts.get(&r) {
            return s.clone();
        }
        let s = self
            .win
            .read(r)
            .map(|v| v.string("m_ClassName").to_string())
            .unwrap_or_default();
        self.scripts.insert(r, s.clone());
        s
    }

    /// A material whose _MainTex isn't the font asset's atlas can't show its glyphs: the text draws
    /// with the font asset's material (inferred: map 50b1ex's text reads in the game).
    fn text_material(&mut self, shared: Option<ObjRef>, font: &Font, node: &str) -> Option<ObjRef> {
        if font.atlas_textures.is_empty() || font.material.is_none() || font.material == shared {
            return shared;
        }
        let main = shared
            .and_then(|m| MaterialData::load(self.win, m).ok())
            .and_then(|m| {
                m.textures
                    .into_iter()
                    .find(|(name, _)| name == "_MainTex")
                    .and_then(|(_, t)| t.texture)
            });
        if main.is_some_and(|t| font.atlas_textures.contains(&t)) {
            return shared;
        }
        self.out.log.push(format!(
            "text {node:?}: its material samples another atlas than {}; drawn with the font's material",
            font.name
        ));
        font.material
    }

    /// `linear`: the vertex colours as a Canvas passes them
    pub(super) fn text_mesh(
        &mut self,
        tmp: &Value,
        file: usize,
        rect: [f32; 4],
        node: &str,
        linear: bool,
    ) -> Result<TextMesh, String> {
        let t0 = (self.now)();
        let win = self.win;
        let font_ref = tmp
            .get("m_fontAsset")
            .and_then(|p| win.resolve(file, p))
            .ok_or("no font asset")?;
        let mut fonts = vec![load_font(win, &mut self.fonts, font_ref)?];
        let params = crate::assets::text::TextParams::from_value(tmp);
        let mut missing = Vec::new();
        let quads = crate::assets::text::layout(
            &params,
            rect,
            &mut fonts,
            &mut |r| load_font(win, &mut self.fonts, r).ok(),
            &mut missing,
        );
        if !missing.is_empty() {
            self.out.log.push(format!(
                "text {node:?}: no glyph for {:?} in {}",
                missing.iter().collect::<String>(),
                fonts[0].name
            ));
        }
        let graphic = quads
            .iter()
            .all(|q| q.color == params.color)
            .then(|| Graphic {
                color: params.color,
                linear,
                sprites: Vec::new(),
            });
        let mut mesh = crate::assets::text::mesh(&quads, fonts.len(), &format!("text {node}"));
        if linear {
            let as_canvas = Graphic {
                color: params.color,
                linear,
                sprites: Vec::new(),
            };
            for c in &mut mesh.colors {
                *c = as_canvas.vertex_color(*c);
            }
        }
        let mesh = self.push_mesh(&mesh);
        let shared = tmp
            .get("m_sharedMaterial")
            .and_then(|p| self.win.resolve(file, p));
        let mut materials = vec![self.text_material(shared, &fonts[0], node)];
        materials.extend(fonts[1..].iter().map(|f| f.material));
        self.out.stats.texts += 1;
        self.text_ms += (self.now)() - t0;
        Ok(TextMesh {
            mesh,
            materials,
            graphic,
        })
    }

    pub fn prefab(&mut self, root: ObjRef) -> Vec<Node> {
        let pf = match Prefab::load(self.win, root) {
            Ok(p) => p,
            Err(e) => {
                self.out.log.push(format!("prefab {root:?}: {e}"));
                return Vec::new();
            }
        };
        let mut nodes = Vec::new();
        let transform_node: HashMap<ObjRef, usize> = pf
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(i, n)| {
                n.components
                    .iter()
                    .filter(|(c, _)| *c == class::TRANSFORM || *c == class::RECT_TRANSFORM)
                    .map(move |(_, r)| (*r, i))
            })
            .collect();
        for n in &pf.nodes {
            let mut renderers = Vec::new();
            for r in &n.renderers {
                let kind = match r.kind {
                    RendererKind::Mesh => "mesh",
                    RendererKind::Skinned => "skinned",
                    RendererKind::Particles => "particles",
                    RendererKind::Trail => "trail",
                    RendererKind::Other(_) => "other",
                };
                let mesh = if matches!(r.kind, RendererKind::Mesh) {
                    match (r.mesh, r.builtin_mesh) {
                        (Some(m), _) => self.mesh(m).map(MeshRef::Bundle),
                        (None, Some(b)) => Some(MeshRef::Builtin(b)),
                        _ => None,
                    }
                } else {
                    None
                };
                // a skinned renderer's `mesh` stays None: the engine skins it
                let skinned = match (&r.kind, r.mesh) {
                    (RendererKind::Skinned, Some(m)) => {
                        self.mesh(m).map(|mesh| crate::pack::SkinnedRenderer {
                            mesh,
                            bones: r
                                .bones
                                .iter()
                                .map(|b| b.and_then(|b| transform_node.get(&b).copied()))
                                .collect(),
                            root: r.root_bone.and_then(|b| transform_node.get(&b).copied()),
                            bounds: r.aabb,
                            quality: r.quality,
                            update_when_offscreen: r.update_when_offscreen,
                        })
                    }
                    _ => None,
                };
                let materials = if mesh.is_some() || skinned.is_some() || r.trail.is_some() {
                    r.materials
                        .iter()
                        .map(|m| m.and_then(|m| self.material(m)))
                        .collect()
                } else {
                    Vec::new()
                };
                if skinned.is_some() {
                    self.out.stats.skinned += 1;
                }
                renderers.push(Renderer {
                    mesh,
                    materials,
                    kind: kind.into(),
                    enabled: r.enabled,
                    skinned,
                    cast_shadows: r.cast_shadows,
                    receive_shadows: r.receive_shadows,
                    sorting_order: r.sorting_order as i16,
                    canvas: None,
                    graphic: None,
                    frames: Vec::new(),
                    trail: r.trail.clone(),
                });
            }
            // TextMeshPro: the text baked into the MeshRenderer it fills at run time
            for &(cid, cref) in &n.components {
                if cid != class::MONO_BEHAVIOUR {
                    continue;
                }
                let Ok(mb) = self.win.read(cref) else {
                    continue;
                };
                if self.script_class(&mb, cref.0) != "TextMeshPro" {
                    continue;
                }
                let rect = n.rect.map_or([0.0; 4], |l| l.rect);
                match self.text_mesh(&mb, cref.0, rect, &n.name, false) {
                    Ok(text) => {
                        let materials: Vec<Option<usize>> = text
                            .materials
                            .iter()
                            .map(|m| m.and_then(|m| self.material(m)))
                            .collect();
                        let mesh = text.mesh;
                        // the game's TMP shows nothing from 1.42.1 on
                        let shown = pack::text_drawn(self.game_version.as_deref());
                        if !shown && !self.out.log.iter().any(|l| l.starts_with("text not drawn")) {
                            self.out.log.push(format!(
                                "text not drawn: Beat Saber {} (TextMeshPro fails from {:?})",
                                self.game_version.as_deref().unwrap_or("?"),
                                pack::TMP_TEXT_FAILS_FROM
                            ));
                        }
                        let enabled = mb.int("m_Enabled") != 0 && shown;
                        let slot = n.renderers.iter().position(|r| {
                            matches!(r.kind, RendererKind::Mesh)
                                && r.mesh.is_none()
                                && r.builtin_mesh.is_none()
                        });
                        match slot {
                            Some(i) => {
                                let r = &mut renderers[i];
                                r.mesh = Some(MeshRef::Bundle(mesh));
                                r.materials = materials;
                                r.kind = "text".into();
                                r.enabled = r.enabled && enabled;
                                r.graphic = text.graphic;
                            }
                            // else one with Unity's defaults (casting on, receiving)
                            None => renderers.push(Renderer {
                                mesh: Some(MeshRef::Bundle(mesh)),
                                materials,
                                kind: "text".into(),
                                enabled,
                                skinned: None,
                                cast_shadows: 1,
                                receive_shadows: true,
                                sorting_order: 0,
                                canvas: None,
                                graphic: text.graphic,
                                frames: Vec::new(),
                                trail: None,
                            }),
                        }
                    }
                    Err(e) => self.out.log.push(format!("text {:?}: {e}", n.name)),
                }
            }
            self.sprite_renderers(n, &mut renderers);
            let other = n
                .components
                .iter()
                .map(|(c, _)| *c)
                .filter(|c| {
                    ![
                        class::TRANSFORM,
                        class::RECT_TRANSFORM,
                        class::MESH_FILTER,
                        class::MESH_RENDERER,
                        class::ANIMATOR,
                        class::LIGHT,
                    ]
                    .contains(c)
                })
                .collect();
            let lights = n
                .components
                .iter()
                .filter(|(c, _)| *c == class::LIGHT)
                .filter_map(|&(_, r)| Some((r, self.win.read(r).ok()?)))
                .map(|(r, v)| {
                    let cookie = matches!(v.int("m_Type"), 0 | 1)
                        .then(|| v.get("m_Cookie").and_then(|p| self.win.resolve(r.0, p)))
                        .flatten()
                        .filter(|&t| self.win.class_of(t) == class::TEXTURE_2D)
                        .and_then(|t| self.texture(t));
                    light(&v, cookie)
                })
                .collect();
            let camera = n
                .components
                .iter()
                .find(|(c, _)| *c == class::CAMERA)
                .and_then(|&(_, r)| {
                    let v = self.win.read(r).ok()?;
                    let target = v
                        .get("m_TargetTexture")
                        .and_then(|p| self.win.resolve(r.0, p))
                        .and_then(|t| self.texture(t));
                    Some(camera(&v, target))
                });
            let probe = n
                .components
                .iter()
                .find(|(c, _)| *c == class::REFLECTION_PROBE)
                .and_then(|&(_, r)| {
                    let v = self.win.read(r).ok()?;
                    let custom = if v.get("m_Mode").map(|m| m.as_i64()) == Some(2) {
                        v.get("m_CustomBakedTexture")
                            .and_then(|p| self.win.resolve(r.0, p))
                            .and_then(|t| self.texture(t))
                    } else {
                        None
                    };
                    Some(probe(&v, custom))
                });
            let force_field = n
                .components
                .iter()
                .find(|(c, _)| *c == class::PARTICLE_SYSTEM_FORCE_FIELD)
                .and_then(|&(_, r)| {
                    let v = self.win.read(r).ok()?;
                    let pm = v.get("m_Parameters")?;
                    let mut params = crate::assets::particles::psys_value(pm);
                    params["vectorField"] = serde_json::json!(pm
                        .get("m_VectorField")
                        .is_some_and(|p| p.int("m_PathID") != 0));
                    Some(crate::pack::ForceField {
                        enabled: v.int("m_Enabled") != 0,
                        params,
                    })
                });
            // MeshCollider 64, BoxCollider 65, SphereCollider 135, CapsuleCollider 136
            let mut colliders = Vec::new();
            for &(c, r) in n
                .components
                .iter()
                .filter(|(c, _)| [64, 65, 135, 136].contains(c))
            {
                let Ok(v) = self.win.read(r) else { continue };
                let mesh = if c == 64 {
                    v.get("m_Mesh").and_then(|p| self.collider_mesh(r.0, p))
                } else {
                    None
                };
                colliders.push(pack::Collider {
                    class: c,
                    enabled: v.int("m_Enabled") != 0,
                    trigger: v.int("m_IsTrigger") != 0,
                    convex: v.int("m_Convex") != 0,
                    center: v.get("m_Center").map_or([0.0; 3], |x| x.vec3()),
                    size: v.get("m_Size").map_or([1.0; 3], |x| x.vec3()),
                    radius: v.get("m_Radius").map_or(0.5, |x| x.as_f64() as f32),
                    height: v.get("m_Height").map_or(2.0, |x| x.as_f64() as f32),
                    direction: v.get("m_Direction").map_or(1, |x| x.as_i64()),
                    mesh,
                    heightfield: None,
                });
            }
            nodes.push(Node {
                name: n.name.clone(),
                parent: n.parent,
                active: n.active,
                position: n.position,
                rotation: n.rotation,
                scale: n.scale,
                renderers,
                animator: None,
                other,
                lights,
                particle: None,
                video: None,
                layer: n.layer.clamp(0, 31) as u32,
                camera,
                probe,
                force_field,
                colliders,
                position_only: false,
                anchor_reference: n.rect.map(|r| r.anchor_reference),
            });
        }
        self.terrains(&pf, &mut nodes);
        let win = self.win;
        let node_of = |r: ObjRef| {
            pf.nodes
                .iter()
                .position(|n| n.components.iter().any(|(_, c)| *c == r))
        };
        for (ni, n) in pf.nodes.iter().enumerate() {
            let Some(&(_, ps_ref)) = n
                .components
                .iter()
                .find(|(c, _)| *c == class::PARTICLE_SYSTEM)
            else {
                continue;
            };
            let Ok(ps) = win.read(ps_ref) else { continue };
            let rend_ref = n
                .components
                .iter()
                .find(|(c, _)| *c == class::PARTICLE_SYSTEM_RENDERER)
                .map(|(_, r)| *r);
            let rend = rend_ref.and_then(|r| win.read(r).ok());
            let link = |p: &Value| {
                win.resolve(ps_ref.0, p)
                    .and_then(node_of)
                    .map_or(-1, |i| i as i64)
            };
            let mut tag =
                crate::assets::particles::particle_tag(&ps, rend.as_ref(), ni as i64, &link);
            let node_list = |module: &str, field: &str| -> serde_json::Value {
                let list = ps.get(module).map(|m| m.array(field)).unwrap_or(&[]);
                serde_json::Value::Array(
                    list.iter()
                        .map(|p| {
                            win.resolve(ps_ref.0, p)
                                .map_or(serde_json::Value::Null, |r| {
                                    serde_json::json!(node_of(r).map_or(-1, |i| i as i64))
                                })
                        })
                        .collect(),
                )
            };
            if tag["modules"]["ExternalForcesModule"].is_object() {
                tag["modules"]["ExternalForcesModule"]["influenceList"] =
                    node_list("ExternalForcesModule", "influenceList");
            }
            if tag["modules"]["CollisionModule"].is_object() {
                tag["modules"]["CollisionModule"]["planes"] =
                    node_list("CollisionModule", "m_Planes");
            }
            if tag["modules"]["ShapeModule"]["type"].as_i64() == Some(6) {
                let mesh = ps
                    .get("ShapeModule")
                    .and_then(|s| s.get("m_Mesh"))
                    .and_then(|p| self.win.resolve(ps_ref.0, p));
                if let Some(m) = mesh.and_then(|m| MeshData::load(self.win, m).ok()) {
                    tag["modules"]["ShapeModule"]["mesh"] =
                        crate::assets::particles::shape_mesh(&m);
                }
            }
            let (mut material, mut trail_material, mut meshes) = (None, None, Vec::new());
            let sheet_texture = self.particle_sprite_sheet(&n.name, &ps, ps_ref, &mut tag);
            if let (Some(r), Some(rr)) = (&rend, rend_ref) {
                let first = r
                    .array("m_Materials")
                    .first()
                    .and_then(|m| win.resolve(rr.0, m));
                material = match sheet_texture {
                    Some(t) => first.and_then(|m| self.particle_sheet_material(m, t)),
                    None => first.and_then(|m| self.material(m)),
                };
                // the TrailModule's material: the second slot
                if tag["modules"]["TrailModule"].is_object() {
                    trail_material = r
                        .array("m_Materials")
                        .get(1)
                        .and_then(|m| win.resolve(rr.0, m))
                        .and_then(|m| self.material(m));
                }
                for key in ["m_Mesh", "m_Mesh1", "m_Mesh2", "m_Mesh3"] {
                    if let Some(m) = r.get(key).and_then(|p| win.resolve(rr.0, p)) {
                        if let Some(i) = self.mesh(m) {
                            meshes.push(MeshRef::Bundle(i));
                        }
                    } else if let Some(b) = r.get(key).and_then(|p| win.builtin(rr.0, p)) {
                        meshes.push(MeshRef::Builtin(b));
                    }
                }
            }
            nodes[ni].particle = Some(crate::pack::ParticleSystem {
                tag,
                material,
                meshes,
                trail_material,
            });
        }
        // VideoPlayers: the RenderTexture (2) and MaterialOverride (3) modes are drawn
        for (ni, n) in pf.nodes.iter().enumerate() {
            let Some(&(_, vref)) = n.components.iter().find(|(c, _)| *c == class::VIDEO_PLAYER)
            else {
                continue;
            };
            let Ok(vp) = self.win.read(vref) else {
                continue;
            };
            let render_mode = vp.int("m_RenderMode");
            let enabled = vp.int("m_Enabled") != 0;
            // m_DataSource 1: a URL
            let video = if vp.int("m_DataSource") == 0 {
                vp.get("m_VideoClip")
                    .and_then(|p| self.win.resolve(vref.0, p))
                    .and_then(|c| self.video(c))
            } else {
                None
            };
            let mut target_texture = if render_mode == 2 {
                vp.get("m_TargetTexture")
                    .and_then(|p| self.win.resolve(vref.0, p))
                    .and_then(|t| self.texture(t))
            } else {
                None
            };
            // MaterialOverride: the clip plays into m_TargetMaterialProperty ("_MainTex" when
            // empty) of m_TargetMaterialRenderer (none: the GameObject's first Renderer)
            if render_mode == 3 && enabled {
                if let Some(v) = video {
                    let renderer_classes = [
                        class::MESH_RENDERER,
                        class::SKINNED_MESH_RENDERER,
                        class::PARTICLE_SYSTEM_RENDERER,
                    ];
                    let target = match vp
                        .get("m_TargetMaterialRenderer")
                        .and_then(|p| self.win.resolve(vref.0, p))
                    {
                        Some(cref) => pf.nodes.iter().enumerate().find_map(|(tn, t)| {
                            t.components
                                .iter()
                                .filter(|(c, _)| renderer_classes.contains(c))
                                .position(|(_, r)| *r == cref)
                                .map(|ri| (tn, ri))
                        }),
                        None => (!nodes[ni].renderers.is_empty()).then_some((ni, 0)),
                    };
                    let prop = match vp.string("m_TargetMaterialProperty") {
                        "" => "_MainTex".to_string(),
                        s => s.to_string(),
                    };
                    match target.filter(|&(tn, ri)| nodes[tn].renderers.get(ri).is_some_and(|r| r.materials.iter().any(|m| m.is_some()))) {
                        Some((tn, ri)) => {
                            let clip = &self.out.videos[v];
                            self.out.textures.push(crate::pack::Texture {
                                name: format!("{} (VideoPlayer)", n.name),
                                width: clip.width.max(1),
                                height: clip.height.max(1),
                                faces: 1,
                                layers: 0,
                                depth: 0,
                                mips: 1,
                                format: crate::pack::TextureFormat::Rgba8,
                                srgb: clip.srgb,
                                filter: 1,
                                wrap_u: 1,
                                wrap_v: 1,
                                wrap_w: 1,
                                aniso: 1,
                                levels: Vec::new(),
                                render_target: Some(crate::pack::RenderTexture { color_format: if clip.srgb { 4 } else { 8 }, depth_bits: 0, samples: 1, video: Some(v) }),
                            });
                            let ti = self.out.textures.len() - 1;
                            target_texture = Some(ti);
                            for slot in 0..nodes[tn].renderers[ri].materials.len() {
                                let Some(m) = nodes[tn].renderers[ri].materials[slot] else { continue };
                                let mut copy = self.out.materials[m].clone();
                                match copy.textures.iter_mut().find(|t| t.name == prop) {
                                    Some(t) => t.texture = Some(ti),
                                    None => copy.textures.push(crate::pack::TextureBinding { name: prop.clone(), texture: Some(ti), scale: [1.0, 1.0], offset: [0.0, 0.0] }),
                                }
                                self.out.materials.push(copy);
                                let ci = self.out.materials.len() - 1;
                                nodes[tn].renderers[ri].materials[slot] = Some(ci);
                                self.override_copies.push((ci, m));
                                let pending: Vec<_> = self.caster_pending.iter().filter(|e| e.0 == m).cloned().collect();
                                for mut e in pending {
                                    e.0 = ci;
                                    self.caster_pending.push(e);
                                }
                            }
                        }
                        None => self.out.log.push(format!("video player {:?}: MaterialOverride target renderer not found (or without materials): not drawn", n.name)),
                    }
                }
            }
            if enabled && (target_texture.is_none() || video.is_none()) {
                self.out.log.push(format!(
                    "video player {:?}: render mode {render_mode}, data source {} not drawn",
                    n.name,
                    vp.int("m_DataSource")
                ));
            }
            // the game shows an sRGB clip's frames sRGB-decoded: the RenderTexture stays sRGB so
            // the copied (encoded) frames sample linear
            if let (Some(t), Some(v)) = (target_texture, video) {
                if self.out.videos[v].srgb {
                    self.out.textures[t].srgb = true;
                }
                if let Some(rt) = self.out.textures[t].render_target.as_mut() {
                    rt.video = Some(v);
                }
            }
            nodes[ni].video = Some(crate::pack::VideoPlayer {
                video,
                enabled,
                play_on_awake: vp.int("m_PlayOnAwake") != 0,
                looping: vp.int("m_Looping") != 0,
                speed: vp.get("m_PlaybackSpeed").map_or(1.0, |v| v.as_f64() as f32),
                render_mode,
                target_texture,
                aspect: vp.int("m_AspectRatio"),
            });
        }
        for (ni, n) in pf.nodes.iter().enumerate() {
            for (cid, cref) in &n.components {
                if *cid != class::ANIMATOR {
                    continue;
                }
                let Ok(a) = self.win.read(*cref) else {
                    continue;
                };
                let controller = a
                    .get("m_Controller")
                    .and_then(|p| self.win.resolve(cref.0, p))
                    .and_then(|c| self.controller(c));
                let avatar = a
                    .get("m_Avatar")
                    .and_then(|p| self.win.resolve(cref.0, p))
                    .and_then(|av| self.avatar(av));
                nodes[ni].animator = Some(Animator {
                    controller,
                    enabled: a.int("m_Enabled") != 0,
                    paths: crate::convert::animation::subtree_paths(&nodes, ni),
                    avatar,
                });
            }
        }
        self.sprite_frames(&pf, &mut nodes);
        self.canvases(&pf, &mut nodes);
        nodes
    }
}
