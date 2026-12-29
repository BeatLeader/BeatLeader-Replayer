use std::collections::HashMap;

use crate::{AssetBundle, ObjRef, Value};

#[derive(Debug, Clone, Copy)]
pub(super) struct Glyph {
    pub(super) bx: f32,
    pub(super) by: f32,
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) adv: f32,
    pub(super) rect: [f32; 4],
    pub(super) scale: f32,
}

/// TMP_FontAsset 1.1.0 (m_FaceInfo, m_GlyphTable, m_CharacterTable).
#[derive(Debug, Clone)]
pub struct Font {
    pub r: ObjRef,
    pub name: String,
    pub material: Option<ObjRef>,
    pub atlas_textures: Vec<ObjRef>,
    pub(super) point_size: f32,
    pub(super) face_scale: f32,
    pub(super) line_height: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) tab_width: f32,
    pub(super) padding: f32,
    pub(super) atlas: [f32; 2],
    pub(super) glyphs: HashMap<u32, Glyph>,
    pub(super) chars: HashMap<u32, (u32, f32)>,
    /// font units: (first's x placement, x advance; second's x placement, y placement)
    pub(super) kerning: HashMap<(u32, u32), [f32; 4]>,
    pub(super) weights: Vec<Option<ObjRef>>,
    pub(super) italic_style: f32,
    pub(super) bold_spacing: f32,
}

impl Font {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<Font, String> {
        let v = ab.read(r).map_err(|e| e.to_string())?;
        let fi = v
            .get("m_FaceInfo")
            .ok_or("TMP font asset without m_FaceInfo (a pre-1.4 font asset)")?;
        if v.array("m_GlyphTable").is_empty() {
            return Err(format!(
                "{}: no glyph table (a pre-1.4 font asset)",
                v.string("m_Name")
            ));
        }
        let mut glyphs = HashMap::new();
        for g in v.array("m_GlyphTable") {
            let m = g.get("m_Metrics").ok_or("glyph without metrics")?;
            let rc = g.get("m_GlyphRect").ok_or("glyph without rect")?;
            glyphs.insert(
                g.int("m_Index") as u32,
                Glyph {
                    bx: m.float("m_HorizontalBearingX"),
                    by: m.float("m_HorizontalBearingY"),
                    w: m.float("m_Width"),
                    h: m.float("m_Height"),
                    adv: m.float("m_HorizontalAdvance"),
                    rect: [
                        rc.int("m_X") as f32,
                        rc.int("m_Y") as f32,
                        rc.int("m_Width") as f32,
                        rc.int("m_Height") as f32,
                    ],
                    scale: g.get("m_Scale").map_or(1.0, |s| s.as_f64() as f32),
                },
            );
        }
        let chars = v
            .array("m_CharacterTable")
            .iter()
            .map(|c| {
                (
                    c.int("m_Unicode") as u32,
                    (
                        c.int("m_GlyphIndex") as u32,
                        c.get("m_Scale").map_or(1.0, |s| s.as_f64() as f32),
                    ),
                )
            })
            .collect();
        let mut kerning = HashMap::new();
        if let Some(t) = v.get("m_FontFeatureTable") {
            for p in t.array("m_GlyphPairAdjustmentRecords") {
                let (Some(a), Some(b)) = (
                    p.get("m_FirstAdjustmentRecord"),
                    p.get("m_SecondAdjustmentRecord"),
                ) else {
                    continue;
                };
                let rec =
                    |x: &Value, k: &str| x.get("m_GlyphValueRecord").map_or(0.0, |r| r.float(k));
                kerning.insert(
                    (a.int("m_GlyphIndex") as u32, b.int("m_GlyphIndex") as u32),
                    [
                        rec(a, "m_XPlacement"),
                        rec(a, "m_XAdvance"),
                        rec(b, "m_XPlacement"),
                        rec(b, "m_YPlacement"),
                    ],
                );
            }
        }
        let weights = v
            .array("m_FontWeightTable")
            .iter()
            .map(|w| w.get("regularTypeface").and_then(|p| ab.resolve(r.0, p)))
            .collect();
        let atlas = [
            v.int("m_AtlasWidth").max(1) as f32,
            v.int("m_AtlasHeight").max(1) as f32,
        ];
        Ok(Font {
            r,
            name: v.string("m_Name").to_string(),
            material: v.get("material").and_then(|p| ab.resolve(r.0, p)),
            atlas_textures: v
                .array("m_AtlasTextures")
                .iter()
                .filter_map(|p| ab.resolve(r.0, p))
                .collect(),
            point_size: fi.float("m_PointSize").max(1e-3),
            face_scale: fi.get("m_Scale").map_or(1.0, |s| s.as_f64() as f32),
            line_height: fi.float("m_LineHeight"),
            ascent: fi.float("m_AscentLine"),
            descent: fi.float("m_DescentLine"),
            tab_width: fi.float("m_TabWidth"),
            padding: v.int("m_AtlasPadding") as f32,
            atlas,
            glyphs,
            chars,
            kerning,
            weights,
            italic_style: v.float("italicStyle"),
            bold_spacing: v.float("boldSpacing"),
        })
    }
}
