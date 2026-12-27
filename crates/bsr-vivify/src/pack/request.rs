use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Blob;

/// Container names lower-case; the CRCs from Info.dat `_assetBundle`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Request {
    pub prefabs: Vec<String>,
    pub materials: Vec<String>,
    pub windows_crc: Option<u64>,
    pub android_crc: Option<u64>,
    /// None: the Windows bundle's DXBC, the Android bundle's GLSL where a translation fails; "glsl"
    /// / "dxbc" only
    #[serde(default)]
    pub shaders: Option<String>,
    /// the replay's Beat Saber version ("1.40.8_7379")
    #[serde(default)]
    pub game_version: Option<String>,
    #[serde(default)]
    pub keywords: Vec<(String, String)>,
    #[serde(default)]
    pub textures: Vec<String>,
    /// (material, texture property) a SetMaterialProperty sets
    #[serde(default)]
    pub texture_props: Vec<(String, String)>,
    /// a SetRenderingSettings `pixelLightCount` above 0: the materials keep their ForwardAdd pass
    #[serde(default)]
    pub pixel_lights: bool,
    /// a SetRenderingSettings `softParticles` other than 0: SOFTPARTICLES_ON switches
    #[serde(default)]
    pub soft_particles: bool,
    /// a SetRenderingSettings `shadows` of 2 (All): Soft lights' SHADOWS_SOFT variants
    #[serde(default)]
    pub soft_shadows: bool,
    #[serde(default)]
    pub prefab_roots: Vec<PrefabRoot>,
}

/// An InstantiatePrefab's TransformData on the spawned root (Unity euler degrees); what it leaves
/// out keeps the prefab root's own.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PrefabRoot {
    pub prefab: String,
    pub position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 3]>,
    pub scale: Option<[f32; 3]>,
}

/// The game's TextMeshPro fails on the bundles' TMP 1.1.0 font assets from this version on: no
/// Vivify text shows (1.40.8 draws it; 1.41.x / 1.42.0 untested).
pub const TMP_TEXT_FAILS_FROM: Option<[u32; 3]> = Some([1, 42, 1]);

/// an unknown version draws it
pub fn text_drawn(game_version: Option<&str>) -> bool {
    let (Some(from), Some(v)) = (TMP_TEXT_FAILS_FROM, game_version) else {
        return true;
    };
    let mut parts = v
        .split('_')
        .next()
        .unwrap_or("")
        .split('.')
        .map(|x| x.parse::<u32>().ok());
    let mut ver = [0u32; 3];
    for slot in ver.iter_mut() {
        match parts.next() {
            Some(Some(n)) => *slot = n,
            Some(None) => return true,
            None => break,
        }
    }
    ver < from
}

/// TextMeshPro text draws only for game versions on the same side of the text gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    pub text_drawn: bool,
    pub has_text: bool,
}

impl Content {
    pub fn new(game_version: Option<&str>, has_text: bool) -> Content {
        Content {
            text_drawn: text_drawn(game_version),
            has_text,
        }
    }

    pub fn fits(&self, game_version: Option<&str>) -> bool {
        !self.has_text || self.text_drawn == text_drawn(game_version)
    }
}

/// a pack that does not read: true (converted again rather than kept)
pub fn has_text(pack: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Head {
        #[serde(default)]
        sections: Option<BTreeMap<String, Blob>>,
    }
    let read = || -> Option<bool> {
        let len = u32::from_le_bytes(pack.get(12..16)?.try_into().ok()?) as usize;
        let head: Head = serde_json::from_slice(pack.get(16..16usize.checked_add(len)?)?).ok()?;
        let Some(blob) = head.sections.as_ref().and_then(|s| s.get("prefabs")) else {
            return Some(false);
        };
        let at = (16 + len)
            .div_ceil(16)
            .checked_mul(16)?
            .checked_add(usize::try_from(blob.offset).ok()?)?;
        let prefabs = pack.get(at..at.checked_add(usize::try_from(blob.len).ok()?)?)?;
        Some(prefabs.windows(13).any(|w| w == b"\"kind\":\"text\""))
    };
    read().unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{MAGIC, VERSION};

    #[test]
    fn text_by_game_version() {
        assert!(text_drawn(Some("1.40.8_7379")));
        assert!(text_drawn(Some("1.29.1_4575554838")));
        assert!(text_drawn(Some("1.42.0")));
        assert!(!text_drawn(Some("1.42.1_123")));
        assert!(!text_drawn(Some("1.44.1_20239")));
        assert!(text_drawn(None));
        assert!(text_drawn(Some("")));
    }

    fn prefabs_pack(prefabs: &str) -> Vec<u8> {
        #[derive(Serialize)]
        struct Head {
            sections: BTreeMap<&'static str, Blob>,
        }
        let blob = Blob {
            offset: 0,
            len: prefabs.len() as u64,
        };
        let head = serde_json::to_string(&Head {
            sections: BTreeMap::from([("prefabs", blob)]),
        })
        .unwrap();
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&VERSION.to_le_bytes());
        b.extend_from_slice(&(head.len() as u32).to_le_bytes());
        b.extend_from_slice(head.as_bytes());
        while !b.len().is_multiple_of(16) {
            b.push(0);
        }
        b.extend_from_slice(prefabs.as_bytes());
        b
    }

    #[test]
    fn packs_with_text() {
        assert!(has_text(&prefabs_pack("[{\"kind\":\"text\",\"x\":1}]")));
        assert!(!has_text(&prefabs_pack("[{\"kind\":\"mesh\"}]")));
        assert!(has_text(MAGIC));
        let mut cut = prefabs_pack("[{\"kind\":\"mesh\"}]");
        cut.truncate(cut.len() - 1);
        assert!(has_text(&cut));
        assert!(Content::new(Some("1.40.8_1"), false).fits(Some("1.44.1_1")));
        assert!(!Content::new(Some("1.40.8_1"), true).fits(Some("1.44.1_1")));
        assert!(Content::new(Some("1.44.0"), true).fits(Some("1.44.1_1")));
        assert!(Content::new(None, true).fits(Some("1.40.8")));
    }
}
