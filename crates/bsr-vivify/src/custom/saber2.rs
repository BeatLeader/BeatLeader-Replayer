//! A .saber2: a zip with metadata.json and one bundle per platform, as SabersCore's Saber2Loader
//! reads it. Its colorers give single material slots a color of the player's scheme.
use super::saber::{level_start, offset, Hand, Saber, SlotTint, Trail};
use super::*;
use crate::pack::{SaberTrailKind, SchemeColor, SchemeTint, TrailColor};

const PREFAB: &str = "CustomSaber";
const WHITE: [f32; 4] = [1.0; 4];

pub(super) struct Package {
    pub bundle_bytes: Vec<u8>,
    pub bundle: AssetBundle,
    pub saber: Saber,
}

/// None for the other zip, CustomModels' package.json.
pub(super) fn open(bytes: &[u8]) -> Result<Option<Package>, String> {
    let entry = |name: &str| match bsr_format::zip::read_zip_entry(bytes, name, MAX_BUNDLE) {
        Ok(Some(e)) if !e.crc_ok => Err(format!("saber zip: {name} fails its checksum")),
        other => other.map_err(|e| format!("saber zip: {e}")),
    };
    let Some(metadata) = entry("metadata.json")? else {
        return Ok(None);
    };
    let metadata: Json =
        serde_json::from_slice(&metadata.data).map_err(|e| format!("metadata.json: {e}"))?;
    let file = pc_bundle(&metadata).ok_or("metadata.json names no PC bundle")?;
    let bundle_bytes = entry(file)?
        .ok_or_else(|| format!("the saber zip has no {file}"))?
        .data;
    let bundle = parse(&bundle_bytes, ModelKind::Saber)?;
    let saber = read(&bundle, &metadata)?;
    Ok(Some(Package {
        bundle_bytes,
        bundle,
        saber,
    }))
}

/// Newtonsoft matches property names whatever their case.
fn field<'a>(value: &'a Json, name: &str) -> Option<&'a Json> {
    value
        .as_object()?
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, v)| v)
}

fn pc_bundle(metadata: &Json) -> Option<&str> {
    field(field(field(metadata, "assets")?, "PC")?, "filePath")?.as_str()
}

fn read(bundle: &AssetBundle, metadata: &Json) -> Result<Saber, String> {
    let root = load_asset(bundle, PREFAB, class::GAME_OBJECT)
        .ok_or_else(|| format!("the bundle has no {PREFAB} prefab"))?;
    let prefab = Prefab::load(bundle, root).map_err(|e| e.to_string())?;
    let (at, descriptor) = prefab.nodes[0]
        .components
        .iter()
        .find_map(|&(kind, reference)| {
            let (name, value) = script(bundle, kind, reference)?;
            (name == "SaberDescriptor").then_some((reference, value))
        })
        .ok_or_else(|| format!("the {PREFAB} prefab has no SaberDescriptor"))?;
    let hand = |name: &str| {
        let object = bundle.resolve(at.0, descriptor.get(name)?)?;
        prefab.nodes.iter().position(|n| n.game_object == object)
    };
    let left = hand("leftSaber").ok_or("the SaberDescriptor has no left saber")?;
    // without a right saber the left one is instantiated again in the other hand's colors
    let right = hand("rightSaber");
    let sides = [(left, false), (right.unwrap_or(left), right.is_none())];
    let text = |key: &str, serialized: &str| {
        field(metadata, key)
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| descriptor.string(serialized))
            .to_owned()
    };
    let world = matrices(&prefab, local(&prefab.nodes[0]));
    Ok(Saber {
        loader: Loader::Saber2,
        name: text("modelName", "saberName"),
        author: text("authorName", "authorName"),
        hands: sides.map(|(n, mirrored)| {
            Some(Hand {
                object: prefab.nodes[n].game_object,
                root: (
                    Vec3::ZERO,
                    Quat::IDENTITY,
                    Vec3::from(prefab.nodes[n].scale),
                ),
                tints: tints(bundle, &prefab, n, mirrored),
            })
        }),
        trails: sides.map(|(n, mirrored)| trails(bundle, &prefab, &world, n, mirrored)),
        auxiliary: (!sides.iter().any(|(n, _)| *n == 0)).then_some(root),
        level_start: sides
            .iter()
            .flat_map(|(n, _)| level_start(bundle, &prefab.nodes[*n], "levelStarted"))
            .collect(),
    })
}

/// The scripts called `name` on `hand` and its children, those of inactive objects left out.
fn components(
    bundle: &AssetBundle,
    prefab: &Prefab,
    hand: usize,
    name: &str,
) -> Vec<(usize, ObjRef, Value)> {
    let mut out = Vec::new();
    for (i, node) in prefab.nodes.iter().enumerate() {
        if !descends(prefab, i, hand) || !active_in_hierarchy(prefab, i) {
            continue;
        }
        for &(kind, reference) in &node.components {
            if let Some((found, value)) = script(bundle, kind, reference) {
                if found == name {
                    out.push((i, reference, value));
                }
            }
        }
    }
    out
}

fn tint(value: &Value, mirrored: bool) -> Option<SchemeTint> {
    let color = SchemeColor::from_index(value.int("colorSchemeType"))?;
    Some(SchemeTint {
        property: match value.string("propertyName") {
            "" => "_Color".into(),
            name => name.to_owned(),
        },
        color: if mirrored { color.mirrored() } else { color },
        boost: value.int("useColorBoostEvents") != 0,
        multiplier: value.get("multiplierColor").map_or(WHITE, Value::color),
    })
}

/// MaterialColorer.SetColor: the color times the multiplier on one material of a MeshRenderer.
fn tints(bundle: &AssetBundle, prefab: &Prefab, hand: usize, mirrored: bool) -> Vec<SlotTint> {
    components(bundle, prefab, hand, "MaterialColorer")
        .into_iter()
        .filter_map(|(node, reference, value)| {
            let own = prefab.nodes[node]
                .renderers
                .iter()
                .find(|r| matches!(r.kind, crate::assets::RendererKind::Mesh))
                .map(|r| r.reference);
            Some(SlotTint {
                renderer: value
                    .get("meshRenderer")
                    .and_then(|p| bundle.resolve(reference.0, p))
                    .or(own)?,
                slot: usize::try_from(value.int("materialIndex")).ok()?,
                tint: tint(&value, mirrored)?,
            })
        })
        .collect()
}

/// GetTrailsFromSaber2: each material draws the whole trail. CustomSaberTrail starts white, and its
/// colorers' MaterialPropertyBlock keeps what the earlier ones wrote; the trail's own color and the
/// multipliers are never read.
fn trails(
    bundle: &AssetBundle,
    prefab: &Prefab,
    world: &[Mat4],
    hand: usize,
    mirrored: bool,
) -> Vec<Trail> {
    let scale = Vec3::from(prefab.nodes[hand].scale);
    let colorers = components(bundle, prefab, hand, "TrailColorer");
    let mut out = Vec::new();
    for (node, reference, value) in components(bundle, prefab, hand, "CustomTrail") {
        let point = |field: &str| {
            value
                .get(field)
                .and_then(|p| bundle.resolve(reference.0, p))
                .and_then(|t| transform_node(prefab, t))
                .map(|n| offset(world, hand, n) * scale)
        };
        let (Some(bottom), Some(top)) = (point("bottom"), point("top")) else {
            continue;
        };
        let duration = value.get("length").map_or(0.4, Value::as_f64) as f32;
        if duration.abs() < 1e-6 {
            continue;
        }
        let colors: Vec<(i64, bool, SchemeTint)> = colorers
            .iter()
            .filter(|(n, _, _)| *n == node)
            .filter_map(|(_, _, v)| {
                let tint = SchemeTint {
                    boost: true,
                    multiplier: WHITE,
                    ..tint(v, mirrored)?
                };
                Some((
                    v.int("materialIndex"),
                    v.int("applyToVertexColor") != 0,
                    tint,
                ))
            })
            .collect();
        let vertex = colors
            .iter()
            .rev()
            .find(|(_, vertex, _)| *vertex)
            .map_or(TrailColor::Fixed(WHITE), |(_, _, t)| {
                TrailColor::Scheme(t.color)
            });
        for (slot, material) in value.array("materials").iter().enumerate() {
            let Some(material) = bundle.resolve(reference.0, material) else {
                continue;
            };
            let last = colors.iter().rposition(|(m, _, _)| *m == slot as i64);
            let mut tints: Vec<SchemeTint> = Vec::new();
            for (_, _, tint) in &colors[..last.map_or(0, |k| k + 1)] {
                tints.retain(|t| t.property != tint.property);
                tints.push(tint.clone());
            }
            out.push(Trail {
                material: Some(material),
                bottom,
                top,
                kind: SaberTrailKind {
                    duration,
                    white_section: 0.0,
                    color: vertex,
                    multiplier: WHITE,
                    uv_crop: None,
                },
                tints: Some(tints),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_keys_match_whatever_their_case() {
        let camel = serde_json::json!({ "assets": { "PC": { "filePath": "pc-1" } } });
        let pascal = serde_json::json!({ "Assets": { "pc": { "FilePath": "pc-2" } } });
        assert_eq!(pc_bundle(&camel), Some("pc-1"));
        assert_eq!(pc_bundle(&pascal), Some("pc-2"));
        assert_eq!(pc_bundle(&serde_json::json!({ "assets": {} })), None);
    }

    #[test]
    fn mirroring_swaps_the_hands_and_light_colors_only() {
        for k in 0..9 {
            let color = SchemeColor::from_index(k).unwrap();
            assert_eq!(color.mirrored().mirrored(), color);
        }
        assert_eq!(SchemeColor::LeftSaber.mirrored(), SchemeColor::RightSaber);
        assert_eq!(
            SchemeColor::Environment1Boost.mirrored(),
            SchemeColor::Environment0Boost
        );
        assert_eq!(SchemeColor::Obstacles.mirrored(), SchemeColor::Obstacles);
        assert_eq!(SchemeColor::from_index(9), None);
    }
}
