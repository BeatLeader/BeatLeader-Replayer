//! The in-world HUD and hit scores, driven per frame as web/main.js drives them: hit score quads before the player's
//! frame, the HUD after it. One atlas holds the page's fonts and sprites.

use bsr_player::Player;
use bsr_shell::hit_scores::{self, FrameInputs, HitScores};
use bsr_shell::hsv::Config;
use bsr_shell::hud::{Atlas, Hud, HudSettings, HudUi};
use bsr_shell::json::Json;
use bsr_shell::settings::Settings;
use bsr_shell::tmp_text::TmpFont;

pub(crate) const HUD_FONT_JSON: &str = include_str!("../../../web/assets/fonts/Teko-Bold.json");
pub(crate) const HUD_FONT_PNG: &[u8] = include_bytes!("../../../web/assets/fonts/Teko-Bold.png");
pub(crate) const TMP_FONT_JSON: &str =
    include_str!("../../../web/assets/hitscores/teko-medium-sdf.json");
pub(crate) const TMP_FONT_PNG: &[u8] =
    include_bytes!("../../../web/assets/hitscores/teko-medium-sdf.png");
pub(crate) const SPRITES: [&[u8]; 3] = [
    include_bytes!("../../../web/assets/hitscores/missed-note.png"),
    include_bytes!("../../../web/assets/hitscores/bad-cut-note.png"),
    include_bytes!("../../../web/assets/hitscores/perfect-center-cut-line.png"),
];

/// RGBA as the page's canvas gives it back: premultiplied storage turns transparent pixels black.
fn pixels(png: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    let img = image::load_from_memory(png)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut rgba = img.into_raw();
    for p in rgba.chunks_exact_mut(4) {
        if p[3] == 0 {
            p[..3].fill(0);
        }
    }
    Ok((w, h, rgba))
}

/// (BeatLeader id, the config once fetched).
pub type Remote = Option<(String, Option<Config>)>;

pub struct Overlay {
    hud: Hud,
    hits: HitScores,
    atlas: Atlas,
    shown: bool,
    /// The replay player's config (Apply player's settings) and the shared ?hsvConfig=.
    pub player_config: Remote,
    pub url_config: Remote,
    t0: std::time::Instant,
}

impl Overlay {
    pub fn new() -> Result<Overlay, String> {
        let hud = Hud::new(HUD_FONT_JSON)?;
        let mut atlas = Atlas::default();
        let (w, h, rgba) = pixels(HUD_FONT_PNG)?;
        atlas.put(0, 0, w, h, &rgba);
        // The game's SDF stored as 1 - alpha in rgb: the glyph shader reads 0.5 - median(rgb).
        let (w, h, sdf) = pixels(TMP_FONT_PNG)?;
        let px: Vec<u8> = sdf
            .chunks_exact(4)
            .flat_map(|p| [255 - p[3], 255 - p[3], 255 - p[3], 255])
            .collect();
        atlas.put(0, 512, w, h, &px);
        let sprites: Vec<(usize, usize, Vec<u8>)> = SPRITES
            .iter()
            .map(|p| pixels(p))
            .collect::<Result<_, _>>()?;
        let font = TmpFont::from_json(TMP_FONT_JSON)?;
        let (hits, (ax, ay, aw, ah, arrows)) = HitScores::new(
            font,
            [
                (sprites[0].0, sprites[0].1),
                (sprites[1].0, sprites[1].1),
                (sprites[2].0, sprites[2].1),
            ],
        );
        atlas.put(ax, ay, aw, ah, &arrows);
        for (k, (w, h, rgba)) in sprites.iter().enumerate() {
            let s = hits.sprites[k];
            atlas.put(s.x as usize, s.y as usize, *w, *h, rgba);
        }
        Ok(Overlay {
            hud,
            hits,
            atlas,
            shown: false,
            player_config: None,
            url_config: None,
            t0: std::time::Instant::now(),
        })
    }

    pub fn upload(&mut self, player: &mut Player) {
        if self.atlas.dirty {
            self.atlas.dirty = false;
            player.set_hud_atlas(hud_size(), hud_size(), self.atlas.rgba.clone());
        }
    }

    /// ?hsvConfig=, else the player's config (never in the game's view), else the selected one.
    pub fn resolve(&mut self, s: &Settings, game_view: bool) {
        let usable = |r: &Remote| r.as_ref().and_then(|(_, c)| c.clone());
        let over = usable(&self.url_config).or_else(|| {
            (!game_view && s.truthy("applyPlayerSettings"))
                .then(|| usable(&self.player_config))
                .flatten()
        });
        let selected = s
            .get("hitScoreConfig")
            .filter(|v| v.truthy())
            .map_or_else(|| "master".to_owned(), Json::to_js_string);
        let local: Vec<Json> = s
            .get("hitScoreConfigs")
            .and_then(Json::as_array)
            .map(<[Json]>::to_vec)
            .unwrap_or_default();
        self.hits
            .set_look(hit_scores::resolve(&selected, &local, over.as_ref()));
    }

    /// Before the player's frame; `session`: a replay plays (not a preview).
    pub fn hit_scores(
        &mut self,
        player: &mut Player,
        scene_t: f64,
        session: bool,
        s: &Settings,
        context: Option<f64>,
    ) {
        if !session || !s.truthy("hitScores") {
            if self.shown {
                player.set_hit_score_quads(&[]);
                self.shown = false;
            }
            return;
        }
        let inp = FrameInputs {
            floor_type: player.floor_type(),
            italics_off: s.get("hitScoreItalics") == Some(&Json::Bool(false)),
            context,
        };
        let recs = player.hit_scores(scene_t as f32, 3.0);
        let quads = self.hits.quads(&recs, scene_t, inp);
        if !quads.is_empty() || self.shown {
            player.set_hit_score_quads(&quads);
        }
        self.shown = !quads.is_empty();
    }

    /// After the player's frame: the next frame's quads when they changed.
    pub fn hud(&mut self, player: &mut Player, ui: &HudUi, s: &Settings) {
        let score = if ui.session && !ui.preview {
            player.score_hud()
        } else {
            Vec::new()
        };
        let camera = player.camera_state();
        let now = self.t0.elapsed().as_secs_f64() * 1000.0;
        let set = HudSettings {
            show_hud: s.truthy("showHud"),
            show_fps: s.truthy("showFps"),
        };
        if let Some(q) = self.hud.update(ui, set, &score, &camera, now) {
            player.set_hud(&q);
        }
    }

    /// The HUD texts' first-second fade-in is complete (held shots wait for it).
    pub fn settled(&self) -> bool {
        self.hud.faded_in(self.t0.elapsed().as_secs_f64() * 1000.0)
    }

    pub fn set_button_hover(&mut self, on: bool) {
        self.hud.button_hover = on;
    }

    pub fn button_visible(&self) -> bool {
        self.hud.button_visible
    }
}

fn hud_size() -> u32 {
    bsr_shell::hud::ATLAS_W as u32
}
