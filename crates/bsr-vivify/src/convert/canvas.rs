use std::collections::HashMap;

use super::builder::{push_unique, Builder};
use super::materials::CanvasBlock;
use crate::assets::ugui::{rect_uv, simple_quad, Stencil};
use crate::assets::{Prefab, SpriteData};
use crate::pack::{self, AnimTarget, CanvasPlace, Graphic, MeshRef, Node, Renderer};
use crate::{class, AssetBundle, ObjRef, Value};

/// RenderMode.WorldSpace
const WORLD_SPACE: i64 = 2;

#[derive(Debug, Clone, Copy)]
struct CanvasComponent {
    enabled: bool,
    render_mode: i64,
    override_sorting: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphicKind {
    Image,
    Text,
}

struct GraphicComponent {
    kind: GraphicKind,
    value: Value,
    file: usize,
    enabled: bool,
}

#[derive(Debug, Clone, Copy)]
struct MaskComponent {
    enabled: bool,
    show_graphic: bool,
}

#[derive(Default)]
struct CanvasNode {
    canvas: Option<CanvasComponent>,
    graphic: Option<GraphicComponent>,
    mask: Option<MaskComponent>,
}

impl CanvasNode {
    /// MaskUtilities.GetStencilDepth counts a Mask whose own graphic is active
    fn masks(&self) -> bool {
        self.mask.is_some_and(|m| m.enabled) && self.graphic.as_ref().is_some_and(|g| g.enabled)
    }
}

/// A Graphic's draw and, for a Mask's graphic, the pop drawn after the Mask's children.
struct GraphicDraw {
    renderer: Renderer,
    pop: Option<Renderer>,
}

/// From 1.42.1 a 3D TextMeshPro stalls every UGUI rebuild: canvases built after one shows never draw.
pub fn canvases_drawn(win: &AssetBundle, prefabs: &[String], game_version: Option<&str>) -> bool {
    if pack::text_drawn(game_version) {
        return true;
    }
    let is_text = |mb: &Value, file: usize| {
        mb.get("m_Script")
            .and_then(|p| win.resolve(file, p))
            .and_then(|s| win.read(s).ok())
            .is_some_and(|s| s.string("m_ClassName") == "TextMeshPro")
    };
    !prefabs
        .iter()
        .filter_map(|name| win.find(name))
        .filter_map(|r| Prefab::load(win, r).ok())
        .flat_map(|pf| pf.nodes.into_iter().flat_map(|n| n.components.into_iter()))
        .filter(|(c, _)| *c == class::MONO_BEHAVIOUR)
        .any(|(_, r)| {
            win.read(r)
                .is_ok_and(|mb| mb.int("m_Enabled") != 0 && is_text(&mb, r.0))
        })
}

fn lineage(pf: &Prefab, node: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(Some(node), |&n| pf.nodes[n].parent)
}

fn stencil_depth(pf: &Prefab, parts: &[CanvasNode], node: usize, stop: usize) -> u32 {
    if node == stop {
        return 0;
    }
    let mut depth = 0;
    for a in lineage(pf, node).skip(1) {
        if parts[a].masks() {
            depth += 1;
        }
        if a == stop {
            break;
        }
    }
    depth
}

fn pivot_of(rect: [f32; 4]) -> [f32; 2] {
    let axis = |at: f32, size: f32| if size == 0.0 { 0.5 } else { -at / size };
    [axis(rect[0], rect[2]), axis(rect[1], rect[3])]
}

fn next_order(orders: &mut HashMap<usize, u32>, root: usize) -> u32 {
    let o = orders.entry(root).or_default();
    *o += 1;
    *o - 1
}

impl Builder<'_> {
    fn canvas_nodes(&mut self, pf: &Prefab) -> Vec<CanvasNode> {
        let mut out: Vec<CanvasNode> = pf.nodes.iter().map(|_| CanvasNode::default()).collect();
        for (ni, n) in pf.nodes.iter().enumerate() {
            for &(cid, cref) in &n.components {
                let Ok(v) = self.win.read(cref) else {
                    continue;
                };
                match cid {
                    class::CANVAS => {
                        out[ni].canvas = Some(CanvasComponent {
                            enabled: v.int("m_Enabled") != 0,
                            render_mode: v.int("m_RenderMode"),
                            override_sorting: v.int("m_OverrideSorting") != 0,
                        })
                    }
                    class::CANVAS_GROUP if v.float("m_Alpha") != 1.0 => push_unique(
                        &mut self.out.log,
                        format!("canvas group {:?}: alpha not applied", n.name),
                    ),
                    class::MONO_BEHAVIOUR => {
                        let enabled = v.int("m_Enabled") != 0;
                        let kind = match self.script_class(&v, cref.0).as_str() {
                            "Image" => GraphicKind::Image,
                            "TextMeshProUGUI" => GraphicKind::Text,
                            "Mask" => {
                                out[ni].mask = Some(MaskComponent {
                                    enabled,
                                    show_graphic: v.int("m_ShowMaskGraphic") != 0,
                                });
                                continue;
                            }
                            s @ ("RawImage" | "Text" | "RectMask2D") => {
                                push_unique(
                                    &mut self.out.log,
                                    format!("{s} {:?}: not drawn", n.name),
                                );
                                continue;
                            }
                            s @ ("HorizontalLayoutGroup"
                            | "VerticalLayoutGroup"
                            | "GridLayoutGroup"
                            | "ContentSizeFitter"
                            | "AspectRatioFitter")
                                if enabled =>
                            {
                                push_unique(
                                    &mut self.out.log,
                                    format!("{s} {:?}: layout not applied", n.name),
                                );
                                continue;
                            }
                            _ => continue,
                        };
                        out[ni].graphic = Some(GraphicComponent {
                            kind,
                            value: v,
                            file: cref.0,
                            enabled,
                        });
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Per Image node the sprites its Animators' m_Sprite curves show: (clip, mapping key, sprite).
    fn animated_sprites(
        &mut self,
        pf: &Prefab,
        nodes: &[Node],
        parts: &[CanvasNode],
    ) -> HashMap<usize, Vec<(usize, usize, ObjRef)>> {
        let mut out: HashMap<usize, Vec<(usize, usize, ObjRef)>> = HashMap::new();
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
                    .filter(|c| c.target == AnimTarget::GraphicSprite)
                    .map(|c| c.path)
                    .collect();
                for path in paths {
                    let Some(&(_, ni)) = animator.paths.iter().find(|(h, _)| *h == path) else {
                        continue;
                    };
                    let image = parts[ni]
                        .graphic
                        .as_ref()
                        .is_some_and(|g| g.kind == GraphicKind::Image);
                    if !image {
                        push_unique(
                            &mut self.out.log,
                            format!(
                                "clip {:?}: m_Sprite curve on {:?} (no Image): no effect",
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

    /// Graphic.materialForRendering through StencilMaterial.Add, with the CanvasRenderer's texture.
    fn graphic_material(
        &mut self,
        material: Option<ObjRef>,
        texture: Option<ObjRef>,
        stencil: Option<Stencil>,
    ) -> Option<usize> {
        match material {
            Some(m) => self.canvas_material(m, CanvasBlock { texture, stencil }),
            None => {
                let texture = texture.and_then(|t| self.texture(t));
                Some(self.ui_default_material(texture, stencil))
            }
        }
    }

    /// World-space canvases: Image (Simple, or Sliced without borders) and TextMeshProUGUI
    /// graphics in hierarchy order, Mask stencils.
    pub(super) fn canvases(&mut self, pf: &Prefab, nodes: &mut [Node]) {
        let has_canvas = pf
            .nodes
            .iter()
            .any(|n| n.components.iter().any(|(c, _)| *c == class::CANVAS));
        if !has_canvas {
            return;
        }
        if !self.canvases_drawn {
            let line = format!(
                "canvases not drawn: Beat Saber {} (a 3D TextMeshPro stalls UGUI from {:?})",
                self.game_version.as_deref().unwrap_or("?"),
                pack::TMP_TEXT_FAILS_FROM
            );
            push_unique(&mut self.out.log, line);
            return;
        }
        let parts = self.canvas_nodes(pf);
        let sprites = self.animated_sprites(pf, nodes, &parts);
        let mut orders: HashMap<usize, u32> = HashMap::new();
        let mut open: Vec<(usize, usize, Renderer)> = Vec::new();
        for ni in 0..pf.nodes.len() {
            while let Some((mask, _, _)) = open.last() {
                if lineage(pf, ni).any(|a| a == *mask) {
                    break;
                }
                let (mask, root, mut pop) = open.pop().expect("an open mask");
                pop.canvas = Some(CanvasPlace {
                    root,
                    order: next_order(&mut orders, root),
                });
                nodes[mask].renderers.push(pop);
            }
            let Some(g) = &parts[ni].graphic else {
                continue;
            };
            let canvases: Vec<usize> = lineage(pf, ni)
                .filter(|&a| parts[a].canvas.is_some())
                .collect();
            let Some(&root) = canvases.last() else {
                push_unique(
                    &mut self.out.log,
                    format!(
                        "graphic {:?}: outside a canvas: not drawn",
                        pf.nodes[ni].name
                    ),
                );
                continue;
            };
            let canvas = parts[root].canvas.expect("a canvas");
            if !canvas.enabled {
                continue;
            }
            if canvas.render_mode != WORLD_SPACE {
                push_unique(
                    &mut self.out.log,
                    format!(
                        "canvas {:?}: render mode {} not drawn",
                        pf.nodes[root].name, canvas.render_mode
                    ),
                );
                continue;
            }
            let stop = canvases
                .iter()
                .copied()
                .find(|&c| parts[c].canvas.is_some_and(|c| c.override_sorting))
                .unwrap_or(root);
            if stop != root {
                push_unique(
                    &mut self.out.log,
                    format!(
                        "canvas {:?}: its sorting override is drawn in {:?}'s order",
                        pf.nodes[stop].name, pf.nodes[root].name
                    ),
                );
            }
            let depth = stencil_depth(pf, &parts, ni, stop);
            let (stencil, pop_stencil) = if parts[ni].masks() {
                let show = parts[ni].mask.is_some_and(|m| m.show_graphic);
                match Stencil::mask(depth, show) {
                    Some((mask, pop)) => (Some(mask), Some(pop)),
                    None => (None, None),
                }
            } else if g.value.int("m_Maskable") != 0 {
                (Stencil::masked(depth), None)
            } else {
                (None, None)
            };
            let options = sprites.get(&ni).cloned().unwrap_or_default();
            let drawn = match g.kind {
                GraphicKind::Image => self.image(pf, ni, g, stencil, pop_stencil, &options),
                GraphicKind::Text => self.canvas_text(pf, ni, g, stencil),
            };
            let Some(mut drawn) = drawn else {
                continue;
            };
            drawn.renderer.enabled = g.enabled;
            drawn.renderer.canvas = Some(CanvasPlace {
                root,
                order: next_order(&mut orders, root),
            });
            nodes[ni].renderers.push(drawn.renderer);
            if let Some(mut pop) = drawn.pop {
                pop.enabled = g.enabled;
                open.push((ni, root, pop));
            }
        }
        while let Some((mask, root, mut pop)) = open.pop() {
            pop.canvas = Some(CanvasPlace {
                root,
                order: next_order(&mut orders, root),
            });
            nodes[mask].renderers.push(pop);
        }
    }

    fn image(
        &mut self,
        pf: &Prefab,
        ni: usize,
        g: &GraphicComponent,
        stencil: Option<Stencil>,
        pop_stencil: Option<Stencil>,
        options: &[(usize, usize, ObjRef)],
    ) -> Option<GraphicDraw> {
        let name = &pf.nodes[ni].name;
        let v = &g.value;
        let sprite = match v.get("m_Sprite").and_then(|p| self.win.resolve(g.file, p)) {
            Some(r) => match SpriteData::load(self.win, r) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.out.log.push(format!("image {name:?}: sprite: {e}"));
                    return None;
                }
            },
            None => None,
        };
        let ty = v.int("m_Type");
        // Image.OnPopulateMesh: without a sprite Graphic's quad; Sliced without borders is Simple
        let simple = match &sprite {
            None => true,
            Some(s) => ty == 0 || (ty == 1 && s.border == [0.0; 4]),
        };
        if !simple {
            push_unique(
                &mut self.out.log,
                format!("image {name:?}: type {ty} not drawn"),
            );
            return None;
        }
        if sprite.is_some() && ty == 0 && v.int("m_UseSpriteMesh") != 0 {
            push_unique(
                &mut self.out.log,
                format!("image {name:?}: useSpriteMesh drawn as a quad"),
            );
        }
        let color = v.get("m_Color").map_or([1.0; 4], |c| c.color());
        let mut graphic = Graphic {
            color,
            linear: true,
            sprites: Vec::new(),
        };
        let rect = pf.nodes[ni].rect.map_or([0.0; 4], |l| l.rect);
        let preserve = sprite.is_some() && ty == 0 && v.int("m_PreserveAspect") != 0;
        let mesh = simple_quad(
            &format!("image {name}"),
            rect,
            pivot_of(rect),
            sprite.as_ref(),
            preserve,
            graphic.vertex_color(color),
        );
        let mesh = self.push_mesh(&mesh);
        let material = v
            .get("m_Material")
            .and_then(|p| self.win.resolve(g.file, p));
        let texture = sprite.as_ref().and_then(|s| s.texture);
        let mut pop_sprites = Vec::new();
        for &(ci, key, sprite_ref) in options {
            let other = match SpriteData::load(self.win, sprite_ref) {
                Ok(s) => s,
                Err(e) => {
                    self.out
                        .log
                        .push(format!("image {name:?}: animated sprite: {e}"));
                    continue;
                }
            };
            let Some(t) = other.texture else {
                continue;
            };
            let Some(ti) = self.texture(t) else {
                continue;
            };
            let (a, b) = (rect_uv(sprite.as_ref()), rect_uv(Some(&other)));
            let same_shape = a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
                && (!preserve
                    || sprite
                        .as_ref()
                        .is_some_and(|s| s.rect[2] * other.rect[3] == s.rect[3] * other.rect[2]));
            if !same_shape {
                push_unique(
                    &mut self.out.log,
                    format!(
                        "image {name:?}: sprite {:?} drawn with the serialized sprite's quad",
                        other.name
                    ),
                );
            }
            self.out.clips[ci].sprites[key] = Some(ti);
            if graphic.sprites.iter().any(|&(t, _)| t == ti) {
                continue;
            }
            if let Some(m) = self.graphic_material(material, Some(t), stencil) {
                graphic.sprites.push((ti, m));
            }
            if let Some(m) =
                pop_stencil.and_then(|s| self.graphic_material(material, Some(t), Some(s)))
            {
                pop_sprites.push((ti, m));
            }
        }
        let renderer = |material: Option<usize>, graphic: Graphic| Renderer {
            mesh: Some(MeshRef::Bundle(mesh)),
            materials: vec![material],
            kind: "canvas".into(),
            enabled: true,
            skinned: None,
            cast_shadows: 0,
            receive_shadows: false,
            sorting_order: 0,
            canvas: None,
            graphic: Some(graphic),
            frames: Vec::new(),
            trail: None,
        };
        let pop = pop_stencil.map(|s| {
            let m = self.graphic_material(material, texture, Some(s));
            renderer(
                m,
                Graphic {
                    sprites: pop_sprites,
                    ..graphic.clone()
                },
            )
        });
        let m = self.graphic_material(material, texture, stencil);
        Some(GraphicDraw {
            renderer: renderer(m, graphic),
            pop,
        })
    }

    fn canvas_text(
        &mut self,
        pf: &Prefab,
        ni: usize,
        g: &GraphicComponent,
        stencil: Option<Stencil>,
    ) -> Option<GraphicDraw> {
        let n = &pf.nodes[ni];
        let rect = n.rect.map_or([0.0; 4], |l| l.rect);
        let text = match self.text_mesh(&g.value, g.file, rect, &n.name, true) {
            Ok(t) => t,
            Err(e) => {
                self.out.log.push(format!("text {:?}: {e}", n.name));
                return None;
            }
        };
        if crate::assets::text::TextParams::from_value(&g.value).h_align == 8 {
            push_unique(
                &mut self.out.log,
                format!("text {:?}: justified drawn left-aligned", n.name),
            );
        }
        let materials = text
            .materials
            .iter()
            .map(|m| {
                m.and_then(|m| {
                    self.canvas_material(
                        m,
                        CanvasBlock {
                            texture: None,
                            stencil,
                        },
                    )
                })
            })
            .collect();
        Some(GraphicDraw {
            renderer: Renderer {
                mesh: Some(MeshRef::Bundle(text.mesh)),
                materials,
                kind: "canvas".into(),
                enabled: true,
                skinned: None,
                cast_shadows: 0,
                receive_shadows: false,
                sorting_order: 0,
                canvas: None,
                graphic: text.graphic,
                frames: Vec::new(),
                trail: None,
            },
            pop: None,
        })
    }
}
