use super::*;

/// Unity sorts transparent renderers by sorting order before queue. FlyingScoreEffect's text
/// (TextMeshPro) is at 1: after the game's other transparents and ReeSabers' notes (0), before its
/// sabers (20).
const FLYING_SCORE_ORDER: i32 = 1;
pub(super) const BEFORE_FLYING_SCORES: std::ops::Range<i32> = i32::MIN..FLYING_SCORE_ORDER;
pub(super) const AFTER_FLYING_SCORES: std::ops::Range<i32> = FLYING_SCORE_ORDER..i32::MAX;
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
        self.ext = None;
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
        self.objects.ext_on = true;
        Ok(name)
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

    pub fn ext_send(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        message: &bsr_ext::Message<'_>,
    ) {
        if let Some(x) = &mut self.ext {
            x.send(device, queue, message);
            self.objects.ext_hide = x.hide();
        }
    }

    pub fn set_backdrop(&mut self, backdrop: Option<crate::backdrop::Backdrop>) {
        self.backdrop = backdrop;
        if let Some(env) = &mut self.env {
            env.bundles_dirty = true;
        }
    }

    pub fn set_custom(
        &mut self,
        kind: crate::vivify::CustomKind,
        model: Option<crate::vivify::VivifyRenderer>,
    ) {
        self.objects.custom[kind as usize] = model.as_ref().and_then(|v| v.skins.clone());
        self.custom[kind as usize] = model;
    }

    pub fn set_vivify(&mut self, vivify: Option<crate::vivify::VivifyRenderer>) {
        self.objects.vivify = vivify.as_ref().and_then(|v| v.skins.clone());
        self.vivify = vivify;
        // the AudioLink stand-in's theme colours follow the light scheme
        if let (Some(v), Some(s)) = (self.vivify.as_mut(), self.scheme.as_ref()) {
            v.set_audio_link_scheme(s);
        }
    }
}
