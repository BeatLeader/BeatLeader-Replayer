use super::pipelines::{blend, ClassicDesc};
use super::update::{append_groups, note_draws};
use super::*;
use bsr_format::beatmap::ColorType;

#[derive(Clone, Debug, PartialEq)]
pub enum EditorGhost {
    Note {
        world: Mat4,
        color: ColorType,
        dot: bool,
    },
    Bomb {
        world: Mat4,
    },
    Wall {
        world: Mat4,
        width: f32,
        height: f32,
        length: f32,
    },
    Arc {
        state: bsr_game::ArcState,
        path: bsr_game::ArcPath,
    },
    Chain {
        color: ColorType,
        head: Mat4,
        dot: bool,
        links: Vec<Mat4>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorObjects {
    pub ghost: Option<EditorGhost>,
    pub wireframe_walls: bool,
    pub transparent_passed_notes: bool,
    pub dot_angle_tick: bool,
}

impl EditorObjects {
    fn any(&self) -> bool {
        self.ghost.is_some() || self.wireframe_walls || self.transparent_passed_notes
    }

    pub(super) fn passed_before(&self, song_time: f32) -> Option<f32> {
        const MARGIN: f32 = 1e-3;
        self.transparent_passed_notes.then_some(song_time - MARGIN)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Translucency {
    glow: f32,
    cube: f32,
    arrow: f32,
}

const GHOST: Translucency = Translucency {
    glow: 0.55,
    cube: 0.55,
    arrow: 0.65,
};

pub(super) const PASSED: Translucency = Translucency {
    glow: 0.35,
    cube: 0.28,
    arrow: 0.35,
};

impl Translucency {
    pub(super) fn apply(self, mut inst: Instance) -> Instance {
        inst.p[3][0] *= self.glow;
        inst.p[3][2] = self.cube;
        inst.p[3][3] = self.arrow;
        inst
    }
}

pub(super) fn editor_descs() -> [(Kind, ClassicDesc); 4] {
    use wgpu::BlendFactor as B;
    const NOTE: &str = include_str!("../shaders/objects/note.wgsl");
    const ARROW: &str = include_str!("../shaders/objects/arrow.wgsl");
    const WALL: &str = include_str!("../shaders/objects/classic_wall.wgsl");
    let over = blend(B::SrcAlpha, B::OneMinusSrcAlpha, B::Zero, B::One);
    let back = Some(wgpu::Face::Back);
    [
        (
            Kind::WallCoreGrab,
            (WALL, &["EDITOR_WALL"], over, false, None),
        ),
        (
            Kind::NoteCube,
            (NOTE, &["NOTE_TRANSLUCENT"], over, false, back),
        ),
        (
            Kind::Bomb,
            (NOTE, &["NOTE_BOMB", "NOTE_TRANSLUCENT"], over, false, back),
        ),
        (
            Kind::Arrow,
            (ARROW, &["ARROW_TRANSLUCENT"], over, false, back),
        ),
    ]
}

pub(super) struct EditorPipelines {
    wall: wgpu::RenderPipeline,
    cube: wgpu::RenderPipeline,
    bomb: wgpu::RenderPipeline,
    arrow: wgpu::RenderPipeline,
}

impl EditorPipelines {
    pub(super) fn new(source: &mut PipelineSource, device: &wgpu::Device) -> EditorPipelines {
        let [wall, cube, bomb, arrow] =
            editor_descs().map(|(kind, desc)| source.mesh_pipeline(device, kind, " editor", desc));
        EditorPipelines {
            wall,
            cube,
            bomb,
            arrow,
        }
    }
}

pub(super) fn ghost_note(
    ghost: &EditorGhost,
    colors: &ObjectColors,
    bomb_color: [f32; 3],
    note_scale: Option<Mat4>,
) -> Option<(GameplayType, usize, Instance)> {
    let (world, gameplay, rgb, group) = match *ghost {
        EditorGhost::Note { world, color, dot } => {
            let c = colors.for_type(color as i32);
            (
                world,
                GameplayType::Normal,
                [c[0], c[1], c[2]],
                usize::from(dot),
            )
        }
        EditorGhost::Bomb { world } => (world, GameplayType::Bomb, bomb_color, 5),
        EditorGhost::Wall { .. } | EditorGhost::Arc { .. } | EditorGhost::Chain { .. } => {
            return None;
        }
    };
    let mut p = [[0.0; 4]; 9];
    p[0] = linear([rgb[0], rgb[1], rgb[2], 1.0]);
    p[3] = [1.0, (FLAG_CUBE | FLAG_DECALS) as f32, 0.0, 0.0];
    let inst = GHOST.apply(Instance {
        model: note_scale.map_or(world, |s| world * s).to_cols_array_2d(),
        p,
    });
    Some((gameplay, group, inst))
}

impl ObjectRenderer {
    pub(super) fn prepare_editor(&mut self, device: &wgpu::Device) {
        if self.editor_pipelines.is_none() && self.editor.any() {
            self.editor_pipelines = Some(EditorPipelines::new(&mut self.pipeline_source, device));
        }
    }

    pub(super) fn stage_ghost_note(&mut self, note_scale: Option<Mat4>) {
        self.ghost_draws.clear();
        let bomb_color = self.viewer.bomb_color.unwrap_or([BOMB_SIMPLE_COLOR; 3]);
        if let Some(EditorGhost::Chain {
            color,
            head,
            dot,
            links,
        }) = &self.editor.ghost
        {
            let c = self.colors.for_type(*color as i32);
            let rgb = linear([c[0], c[1], c[2], 1.0]);
            let mut groups: [Vec<Instance>; OUTLINE_GROUP] = Default::default();
            let mut p_head = [[0.0; 4]; 9];
            p_head[0] = rgb;
            p_head[3] = [1.0, (FLAG_CUBE | FLAG_DECALS) as f32, 0.0, 0.0];
            groups[2 + usize::from(*dot)].push(GHOST.apply(Instance {
                model: note_scale.map_or(*head, |s| *head * s).to_cols_array_2d(),
                p: p_head,
            }));
            for &link in links {
                let mut p_link = [[0.0; 4]; 9];
                p_link[0] = rgb;
                p_link[3] = [1.0, (FLAG_CUBE | FLAG_DECALS | FLAG_LINK) as f32, 0.0, 0.0];
                groups[4].push(GHOST.apply(Instance {
                    model: note_scale.map_or(link, |s| link * s).to_cols_array_2d(),
                    p: p_link,
                }));
            }
            let ranges = append_groups(&mut self.instances, &groups);
            note_draws(&mut self.ghost_draws, &ranges, self.post_process_enabled);
            return;
        }
        let Some((gameplay, group, inst)) = self
            .editor
            .ghost
            .as_ref()
            .and_then(|ghost| ghost_note(ghost, &self.colors, bomb_color, note_scale))
        else {
            return;
        };
        if self.hidden_objects & hidden::note_bit(gameplay) != 0 {
            return;
        }
        let groups: [Vec<Instance>; OUTLINE_GROUP] =
            std::array::from_fn(|k| if k == group { vec![inst] } else { Vec::new() });
        let ranges = append_groups(&mut self.instances, &groups);
        note_draws(&mut self.ghost_draws, &ranges, self.post_process_enabled);
    }

    pub(super) fn wireframe_pipeline(&self, kind: Kind) -> Option<Option<&wgpu::RenderPipeline>> {
        let p = self
            .editor_pipelines
            .as_ref()
            .filter(|_| self.editor.wireframe_walls)?;
        match kind {
            Kind::WallCoreGrab | Kind::WallCoreAdd | Kind::WallCoreLW => Some(Some(&p.wall)),
            Kind::WallFrame | Kind::WallCoreMul | Kind::WallFakeGlow => Some(None),
            _ => None,
        }
    }

    pub(super) fn encode_ghost_wall<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, gpu: &Gpu) {
        let (Some(k), Some(p)) = (self.ghost_wall, &self.editor_pipelines) else {
            return;
        };
        pass.set_pipeline(&p.wall);
        Self::draw_cmd(
            pass,
            gpu,
            &DrawCmd {
                kind: Kind::WallCoreGrab,
                mesh: Some(MeshId::WallCore),
                vertices: 0,
                instances: k..k + 1,
            },
        );
    }

    pub fn encode_editor_notes<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let Some(p) = &self.editor_pipelines else {
            return;
        };
        if self.ghost_draws.is_empty() && self.passed_draws.is_empty() {
            return;
        }
        let Some(gpu) = self.bind_objects(pass) else {
            return;
        };
        for d in self.ghost_draws.iter().chain(&self.passed_draws) {
            pass.set_pipeline(match d.kind {
                Kind::NoteCube | Kind::NoteCubeLW => &p.cube,
                Kind::Bomb | Kind::BombLW => &p.bomb,
                Kind::Arrow | Kind::ArrowLW => &p.arrow,
                _ => &self.pipelines[&d.kind],
            });
            Self::draw_cmd(pass, gpu, d);
        }
    }
}
