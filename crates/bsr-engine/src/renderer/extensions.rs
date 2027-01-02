use super::*;

/// FlyingScoreEffect's text sorting order: after ReeSabers' notes (0), before its sabers (20).
const FLYING_SCORE_ORDER: i32 = 1;
const BEFORE_FLYING_SCORES: std::ops::Range<i32> = i32::MIN..FLYING_SCORE_ORDER;
const AFTER_FLYING_SCORES: std::ops::Range<i32> = FLYING_SCORE_ORDER..i32::MAX;
pub(super) const ALL_SORTING_ORDERS: std::ops::Range<i32> = i32::MIN..i32::MAX;

/// ReeSabers' transparent renderers sort after the game's in the game's captures, whatever their
/// queue (a blade at 3001 is neither in the wall cores' grab nor erased by a note-cut ring): they
/// come after the last segment's.
pub(super) fn ext_queues(lo: i32, hi: i32) -> std::ops::Range<i32> {
    if lo < TRANSPARENT_QUEUE {
        lo..hi.min(TRANSPARENT_QUEUE)
    } else if hi == i32::MAX {
        TRANSPARENT_QUEUE..hi
    } else {
        0..0
    }
}

/// MainCameraCullingMask: without `debris` (reducedDebris) the main camera's mask leaves out
/// NoteDebris.
pub(super) fn debris_layers(debris: bool) -> u32 {
    if debris {
        u32::MAX
    } else {
        !(1 << bsr_ext::layer::NOTE_DEBRIS)
    }
}

/// CameraUtils' stereo (HMD) or mono (desktop) mask over [`debris_layers`]; the mirror's mask is
/// within the camera's (MirrorRendererSO).
pub(super) fn ext_camera_layers(eye: bsr_ext::Eye, debris: bool) -> u32 {
    let mask = MAIN_CAMERA_LAYERS & debris_layers(debris);
    match eye {
        bsr_ext::Eye::Hmd => bsr_ext::layer::hmd(mask),
        bsr_ext::Eye::Desktop => bsr_ext::layer::desktop(mask),
    }
}

impl Renderer {
    /// Also hands the AssignObjectPrefab skins to the objects renderer. None stops the module;
    /// returns its name, or why it was refused.
    pub fn set_ext(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bridge: Option<Box<dyn crate::ext::ExtBridge>>,
    ) -> Result<String, String> {
        if let Some(mut ext) = self.ext.take() {
            ext.close();
        }
        self.objects.ext_on = false;
        self.objects.ext_hide = Default::default();
        if let Some(t) = self.targets.as_mut() {
            t.ext_screen = None;
        }
        let Some(bridge) = bridge else {
            return Ok(String::new());
        };
        let ext = crate::ext::ExtRenderer::new(
            device,
            queue,
            bridge,
            self.frame_layouts[VARIANT_OBJECTS].clone(),
            SCENE_FORMAT,
            self.depth_format,
            self.samples,
        )?;
        let name = ext.name.clone();
        self.ext = Some(ext);
        self.objects.ext_on = !self.ext_paused;
        Ok(name)
    }

    pub fn set_ext_paused(&mut self, paused: bool) {
        self.ext_paused = paused;
        self.objects.ext_on = self.ext.is_some() && !paused;
        self.objects.ext_frame = None;
        self.objects.ext_hide = match self.ext_drawn() {
            Some(x) => x.hide(),
            None => Default::default(),
        };
        self.ext_side = [None; crate::side_views::SLOTS];
    }

    pub fn ext_paused(&self) -> bool {
        self.ext_paused
    }

    pub(super) fn ext_drawn(&self) -> Option<&crate::ext::ExtRenderer> {
        self.ext.as_ref().filter(|_| !self.ext_paused)
    }

    /// The extension module's frame from the objects' last update without a render (bsr-shot's
    /// frames before a shot); its work runs at once (ExtRenderer::advance).
    pub fn ext_advance(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) {
        let (Some(x), Some(mut input)) = (self.ext.as_mut(), self.objects.ext_frame.take()) else {
            return;
        };
        input.game = self.ext_game;
        input.main_effect = self.post_process;
        let view = self.camera.view();
        let view_proj = self.camera.projection(width as f32 / height.max(1) as f32) * view;
        let layers = ext_camera_layers(self.ext_eye, self.objects.viewer.debris);
        input.views.push(bsr_ext::View {
            kind: bsr_ext::ViewKind::Main,
            index: 0,
            view: view.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            position: self.camera.position.to_array(),
            size: [width, height],
            layers,
            eye: self.ext_eye,
        });
        x.time_scale = self.objects.ext_time_scale;
        x.advance(device, queue, input, &self.objects.ext_events);
        self.objects.ext_hide = x.hide();
    }

    /// The extension module's frame in a render: the main, mirror, prefab camera and side views;
    /// returns the prefab cameras' (id, view index).
    pub(super) fn advance_ext(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frames: &[FrameUniforms; 4],
        mirror: bool,
        game_cameras: bool,
    ) -> Vec<((usize, usize), usize)> {
        let mut ext_cameras = Vec::new();
        let (Some(x), Some(mut input)) = (self.ext.as_mut(), self.objects.ext_frame.take()) else {
            return ext_cameras;
        };
        input.game = self.ext_game;
        input.main_effect = self.post_process;
        let eye = self.ext_eye;
        let view_of = |kind, f: &FrameUniforms, layers| bsr_ext::View {
            kind,
            index: 0,
            view: f.view,
            view_proj: f.view_proj,
            position: [f.camera_pos[0], f.camera_pos[1], f.camera_pos[2]],
            size: [f.screen[0] as u32, f.screen[1] as u32],
            layers,
            eye,
        };
        let camera = self.objects.camera_layers;
        input
            .views
            .push(view_of(bsr_ext::ViewKind::Main, &frames[SLOT_MAIN], camera));
        // the mirror's layers decide what of the module it shows (CameraUtils' SetupMirrorCamera)
        if mirror {
            input.views.push(view_of(
                bsr_ext::ViewKind::Mirror,
                &frames[SLOT_MIRROR],
                bsr_ext::layer::mirror(self.mirror_quality.reflect_layers(), camera),
            ));
        }
        // a prefab camera's own culling mask (CameraUtils leaves it alone, reducedDebris too)
        let cameras = match &self.vivify {
            Some(v) if game_cameras => v.game_cameras(),
            _ => Vec::new(),
        };
        let room = bsr_ext::MAX_VIEWS.saturating_sub(input.views.len());
        for c in cameras.iter().take(room) {
            ext_cameras.push((c.id, input.views.len()));
            input.views.push(bsr_ext::View {
                kind: bsr_ext::ViewKind::Camera,
                index: 0,
                view: c.view.to_cols_array_2d(),
                view_proj: c.view_proj.to_cols_array_2d(),
                position: c.position.to_array(),
                size: c.size,
                layers: c.culling_mask,
                eye,
            });
        }
        // each side view a camera of its own (the blur blades' per-camera reduction), with the
        // main view's layers
        self.ext_side = [None; crate::side_views::SLOTS];
        let [w, h] = self.side_canvas;
        for index in self.side_views.order() {
            let Some(cam) = self.side_views.camera(index, w, h) else {
                continue;
            };
            if input.views.len() >= bsr_ext::MAX_VIEWS {
                break;
            }
            self.ext_side[index] = Some(input.views.len());
            input.views.push(bsr_ext::View {
                kind: bsr_ext::ViewKind::Side,
                index: 0,
                view: cam.view.to_cols_array_2d(),
                view_proj: (cam.proj * cam.view).to_cols_array_2d(),
                position: cam.position.to_array(),
                size: [cam.rect[2], cam.rect[3]],
                layers: camera,
                eye,
            });
        }
        // its work at once: the prefab cameras draw it before the frame's encoder
        x.time_scale = self.objects.ext_time_scale;
        x.advance(device, queue, input, &self.objects.ext_events);
        self.objects.ext_hide = x.hide();
        ext_cameras
    }

    /// The extension module's draws of segment `k`; the last one ends with the flying scores
    /// between the sorting orders below and above them.
    pub(super) fn encode_ext_segment<'p>(
        &'p self,
        pass: &mut wgpu::RenderPass<'p>,
        k: usize,
        mirror: bool,
    ) {
        let (lo, hi) = MAIN_SEGMENTS[k];
        let (kind, slot) = if mirror {
            (bsr_ext::ViewKind::Mirror, SLOT_MIRROR)
        } else {
            (bsr_ext::ViewKind::Main, SLOT_MAIN)
        };
        let last_segment = k + 1 == MAIN_SEGMENTS.len();
        let ext = self.ext_drawn().filter(|_| !self.frame_groups.is_empty());
        if let Some(x) = ext {
            x.encode_scene(
                pass,
                ext_queues(lo, hi),
                if last_segment {
                    BEFORE_FLYING_SCORES
                } else {
                    ALL_SORTING_ORDERS
                },
                kind,
                &self.frame_groups[slot][VARIANT_OBJECTS],
            );
        }
        if last_segment {
            if mirror {
                self.overlay.encode_mirror(pass);
            } else {
                self.overlay.encode(pass);
                self.overlay.encode_editor_grid(pass);
                if !self.frame_groups.is_empty() {
                    pass.set_bind_group(0, &self.frame_groups[slot][VARIANT_OBJECTS], &[]);
                    self.objects.encode_editor_notes(pass);
                }
            }
            if let Some(x) = ext {
                x.encode_scene(
                    pass,
                    ext_queues(lo, hi),
                    AFTER_FLYING_SCORES,
                    kind,
                    &self.frame_groups[slot][VARIANT_OBJECTS],
                );
            }
        }
    }

    pub fn ext_send(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        message: &bsr_ext::Message<'_>,
    ) {
        if let Some(x) = &mut self.ext {
            x.send(device, queue, message);
            if !self.ext_paused {
                self.objects.ext_hide = x.hide();
            }
        }
    }

    pub fn set_backdrop(&mut self, backdrop: Option<crate::backdrop::Backdrop>) {
        self.backdrop = backdrop;
        if let Some(env) = &mut self.env {
            env.bundles_dirty = true;
        }
    }

    pub fn set_flat_backdrop(&mut self, color: Option<[f64; 3]>) {
        if color.is_some() != self.flat_backdrop.is_some() {
            if let Some(env) = &mut self.env {
                env.bundles_dirty = true;
            }
        }
        self.flat_backdrop = color;
    }

    pub fn set_custom(
        &mut self,
        source: usize,
        model: Option<(crate::vivify::CustomKind, crate::vivify::VivifyRenderer)>,
    ) {
        let Some(slot) = self.custom.get_mut(source) else {
            return;
        };
        let (kind, model) = model.unzip();
        self.objects.custom.set(
            source,
            kind.zip(model.as_ref().and_then(|v| v.skins.clone())),
        );
        *slot = model;
    }

    pub fn set_custom_parts(&mut self, source: usize, mask: u32) {
        self.objects.custom.set_parts(source, mask);
    }

    pub fn set_precise_particles(&mut self, on: bool) {
        self.precise_particles = on;
        if let Some(particles) = self.env.as_mut().and_then(|e| e.particles.as_mut()) {
            particles.scene.set_precise(on);
        }
        if let Some(v) = self.vivify.as_mut() {
            v.set_precise_particles(on);
        }
    }

    pub fn set_vivify(&mut self, vivify: Option<crate::vivify::VivifyRenderer>) {
        self.objects.vivify = vivify.as_ref().and_then(|v| v.skins.clone());
        self.vivify = vivify;
        if let Some(v) = self.vivify.as_mut() {
            v.set_precise_particles(self.precise_particles);
        }
        // the AudioLink stand-in's theme colours follow the light scheme
        if let (Some(v), Some(s)) = (self.vivify.as_mut(), self.scheme.as_ref()) {
            v.set_audio_link_scheme(s);
        }
        if let Some(v) = self.vivify.as_mut() {
            v.set_audio_link_player(self.local_player.as_deref());
        }
    }

    pub fn set_local_player_name(&mut self, name: Option<&str>) {
        self.local_player = name.map(str::to_owned);
        if let Some(v) = self.vivify.as_mut() {
            v.set_audio_link_player(name);
        }
    }
}
