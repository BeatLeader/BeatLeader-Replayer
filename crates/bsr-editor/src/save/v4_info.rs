use super::{list, num, quote, Obj};
use crate::info::{InfoDoc, Rgba};

/// ColorExtensions.GetColorFromHtmlString's RRGGBBAA.
fn hex(c: &Rgba, clamped: &mut bool) -> String {
    let mut byte = |v: f64| {
        if !(0.0..=1.0).contains(&v) {
            *clamped = true;
        }
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    format!(
        "{:02X}{:02X}{:02X}{:02X}",
        byte(c.r),
        byte(c.g),
        byte(c.b),
        byte(c.a)
    )
}

pub struct V4Names<'a> {
    pub audio_data: &'a str,
    pub song_duration: f64,
    /// (characteristic, difficulty) -> lightshow file.
    pub lightshow: &'a dyn Fn(&str, &str) -> String,
}

pub fn info_v4(info: &InfoDoc, names: &V4Names) -> (String, Vec<String>) {
    let mut warnings = Vec::new();
    let mut environments = info.environment_names.clone();
    let mut clamped = false;
    let schemes = list(&info.color_schemes, |c| {
        Obj::new()
            .raw("colorSchemeName", quote(&c.name))
            .raw(
                "overrideNotes",
                (c.use_override && c.override_notes).to_string(),
            )
            .raw("saberAColor", quote(&hex(&c.saber_a, &mut clamped)))
            .raw("saberBColor", quote(&hex(&c.saber_b, &mut clamped)))
            .raw("obstaclesColor", quote(&hex(&c.obstacles, &mut clamped)))
            .raw(
                "overrideLights",
                (c.use_override && c.override_lights).to_string(),
            )
            .raw(
                "environmentColor0",
                quote(&hex(&c.environment0, &mut clamped)),
            )
            .raw(
                "environmentColor1",
                quote(&hex(&c.environment1, &mut clamped)),
            )
            .raw(
                "environmentColor0Boost",
                quote(&hex(&c.environment0_boost, &mut clamped)),
            )
            .raw(
                "environmentColor1Boost",
                quote(&hex(&c.environment1_boost, &mut clamped)),
            )
            .end()
    });
    if clamped {
        warnings.push("Color scheme values above 1 are clamped: v4 colors are hex bytes.".into());
    }
    if info
        .color_schemes
        .iter()
        .any(|c| c.environment_w.is_some() || c.environment_w_boost.is_some())
    {
        warnings.push("White environment colors are dropped: v4 color schemes have none.".into());
    }
    let mut beatmaps = Vec::new();
    for set in &info.sets {
        for d in &set.difficulties {
            let environment = info
                .environment_for(&set.characteristic, &d.difficulty)
                .to_string();
            let env = match environments.iter().position(|e| *e == environment) {
                Some(i) => i,
                None => {
                    environments.push(environment);
                    environments.len() - 1
                }
            };
            let mappers = if d.mappers.is_empty() && !info.level_author_name.is_empty() {
                vec![info.level_author_name.clone()]
            } else {
                d.mappers.clone()
            };
            beatmaps.push(
                Obj::new()
                    .raw("characteristic", quote(&set.characteristic))
                    .raw("difficulty", quote(&d.difficulty))
                    .raw(
                        "beatmapAuthors",
                        Obj::new()
                            .raw("mappers", list(&mappers, |m| quote(m)))
                            .raw("lighters", list(&d.lighters, |m| quote(m)))
                            .end(),
                    )
                    .raw("environmentNameIdx", env.to_string())
                    .raw(
                        "beatmapColorSchemeIdx",
                        d.color_scheme.unwrap_or(-1).to_string(),
                    )
                    .raw("noteJumpMovementSpeed", num(d.njs))
                    .raw("noteJumpStartBeatOffset", num(d.offset))
                    .raw("beatmapDataFilename", quote(&d.filename))
                    .raw(
                        "lightshowDataFilename",
                        quote(&(names.lightshow)(&set.characteristic, &d.difficulty)),
                    )
                    .opt("customData", d.custom_data.as_ref())
                    .end(),
            );
        }
    }
    if info.sets.iter().any(|s| s.custom_data.is_some()) {
        warnings.push(
            "Characteristic customData (labels, icons) is dropped: v4 infos have no characteristic list.".into(),
        );
    }
    let out = Obj::new()
        .raw("version", quote("4.0.1"))
        .raw(
            "song",
            Obj::new()
                .raw("title", quote(&info.song_name))
                .raw("subTitle", quote(&info.song_sub_name))
                .raw("author", quote(&info.song_author_name))
                .end(),
        )
        .raw(
            "audio",
            Obj::new()
                .raw("songFilename", quote(&info.song_filename))
                .raw("songDuration", num(names.song_duration))
                .raw("audioDataFilename", quote(names.audio_data))
                .raw("bpm", num(info.bpm))
                .raw("lufs", num(info.lufs))
                .raw("previewStartTime", num(info.preview_start_time))
                .raw("previewDuration", num(info.preview_duration))
                .end(),
        )
        .raw(
            "songPreviewFilename",
            quote(
                info.song_preview_filename
                    .as_deref()
                    .unwrap_or(&info.song_filename),
            ),
        )
        .raw("coverImageFilename", quote(&info.cover_image_filename))
        .raw("environmentNames", list(&environments, |e| quote(e)))
        .raw("colorSchemes", schemes)
        .raw("difficultyBeatmaps", list(beatmaps, |b| b))
        .opt("customData", info.custom_data.as_ref())
        .end();
    (out, warnings)
}
