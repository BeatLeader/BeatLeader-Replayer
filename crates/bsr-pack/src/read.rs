use crate::{tag, Material, Mesh, Meta, Node, Texture, TextureLevel, MAGIC, VERSION};

#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub tag: [u8; 4],
    pub offset: u64,
    pub len: u64,
}

#[derive(Debug)]
pub enum PackError {
    Magic,
    Version(u32),
    Truncated,
    Missing([u8; 4]),
    Json([u8; 4], String),
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PackError::Magic => write!(f, "not a .bsenv pack"),
            PackError::Version(v) => write!(f, "pack version {v}, expected {VERSION}"),
            PackError::Truncated => write!(f, "pack truncated"),
            PackError::Missing(t) => {
                write!(f, "pack has no {} section", String::from_utf8_lossy(t))
            }
            PackError::Json(t, e) => write!(f, "pack section {}: {e}", String::from_utf8_lossy(t)),
        }
    }
}

impl std::error::Error for PackError {}

/// Tables parsed, bulk sections borrowed.
pub struct Pack<'a> {
    pub meta: Meta,
    pub nodes: Vec<Node>,
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub textures: Vec<Texture>,
    /// lighting.json, light-id tables, ...
    pub env_data: serde_json::Value,
    pub vertices: &'a [u8],
    pub indices: &'a [u8],
    pub texels: &'a [u8],
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, PackError> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
        .ok_or(PackError::Truncated)
}

fn u64_at(b: &[u8], at: usize) -> Result<u64, PackError> {
    b.get(at..at + 8)
        .map(|s| u64::from_le_bytes(s.try_into().unwrap()))
        .ok_or(PackError::Truncated)
}

pub fn sections(bytes: &[u8]) -> Result<Vec<Section>, PackError> {
    let table = section_table(bytes)?.ok_or(PackError::Truncated)?;
    if table.iter().any(|s| {
        s.offset
            .checked_add(s.len)
            .is_none_or(|end| end > bytes.len() as u64)
    }) {
        return Err(PackError::Truncated);
    }
    Ok(table)
}

/// For a pack still arriving: None until the table is in.
pub fn section_table(bytes: &[u8]) -> Result<Option<Vec<Section>>, PackError> {
    let n = bytes.len().min(8);
    if bytes[..n] != MAGIC[..n] {
        return Err(PackError::Magic);
    }
    if bytes.len() < 16 {
        return Ok(None);
    }
    let version = u32_at(bytes, 8)?;
    if version != VERSION {
        return Err(PackError::Version(version));
    }
    let count = u32_at(bytes, 12)? as usize;
    if bytes.len() < 16 + count * 24 {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = 16 + i * 24;
        let tag: [u8; 4] = bytes[at..at + 4].try_into().unwrap();
        let offset = u64_at(bytes, at + 8)?;
        let len = u64_at(bytes, at + 16)?;
        if offset.checked_add(len).is_none() {
            return Err(PackError::Truncated);
        }
        out.push(Section { tag, offset, len });
    }
    Ok(Some(out))
}

/// None until the table is in.
pub fn pack_len(bytes: &[u8]) -> Result<Option<u64>, PackError> {
    Ok(section_table(bytes)?.map(|t| t.iter().map(|s| s.offset + s.len).max().unwrap_or(16)))
}

impl<'a> Pack<'a> {
    pub fn read(bytes: &'a [u8]) -> Result<Pack<'a>, PackError> {
        let table = sections(bytes)?;
        Pack::from_table(bytes, &table)
    }

    /// None until every section but the texels is in; `texels` is the prefix so far.
    pub fn read_partial(bytes: &'a [u8]) -> Result<Option<Pack<'a>>, PackError> {
        let Some(table) = section_table(bytes)? else {
            return Ok(None);
        };
        if table
            .iter()
            .any(|s| s.tag != tag::TEXELS && s.offset + s.len > bytes.len() as u64)
        {
            return Ok(None);
        }
        Pack::from_table(bytes, &table).map(Some)
    }

    /// The texel section is cut at the end of `bytes`.
    fn from_table(bytes: &'a [u8], table: &[Section]) -> Result<Pack<'a>, PackError> {
        let find = |t: [u8; 4]| {
            table
                .iter()
                .find(|s| s.tag == t)
                .ok_or(PackError::Missing(t))
        };
        let raw = |t: [u8; 4]| -> Result<&'a [u8], PackError> {
            let s = find(t)?;
            bytes
                .get(s.offset as usize..(s.offset + s.len) as usize)
                .ok_or(PackError::Truncated)
        };
        fn json<T: serde::de::DeserializeOwned>(t: [u8; 4], b: &[u8]) -> Result<T, PackError> {
            serde_json::from_slice(b).map_err(|e| PackError::Json(t, e.to_string()))
        }
        let texels = find(tag::TEXELS)?;
        let (start, end) = (
            texels.offset.min(bytes.len() as u64) as usize,
            (texels.offset + texels.len).min(bytes.len() as u64) as usize,
        );
        Ok(Pack {
            meta: json(tag::META, raw(tag::META)?)?,
            nodes: json(tag::NODES, raw(tag::NODES)?)?,
            meshes: json(tag::MESHES, raw(tag::MESHES)?)?,
            materials: json(tag::MATERIALS, raw(tag::MATERIALS)?)?,
            textures: json(tag::TEXTURES, raw(tag::TEXTURES)?)?,
            env_data: json(tag::ENV_DATA, raw(tag::ENV_DATA)?)?,
            vertices: raw(tag::VERTICES)?,
            indices: raw(tag::INDICES)?,
            texels: &bytes[start..end],
        })
    }

    pub fn level_bytes(&self, level: &TextureLevel) -> &'a [u8] {
        let start = level.offset as usize;
        &self.texels[start..start + level.size as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Writer, VERTEX_STRIDE};

    fn small_pack() -> Vec<u8> {
        let mut w = Writer::default();
        w.json(
            tag::META,
            &Meta {
                env: "t".into(),
                scene: None,
                source: "s".into(),
                vertex_count: 1,
                index_count: 3,
            },
        );
        w.json(tag::NODES, &Vec::<Node>::new());
        w.json(tag::MESHES, &Vec::<Mesh>::new());
        w.json(tag::MATERIALS, &Vec::<Material>::new());
        w.json(tag::TEXTURES, &Vec::<Texture>::new());
        w.json(tag::ENV_DATA, &serde_json::json!({"lighting": {}}));
        w.raw(tag::VERTICES, vec![7; VERTEX_STRIDE]);
        w.raw(tag::INDICES, vec![1, 0, 2, 0, 3, 0]);
        w.raw(tag::TEXELS, (0..100u8).collect());
        w.finish()
    }

    #[test]
    fn partial_reads_follow_the_bytes() {
        let bytes = small_pack();
        let whole = Pack::read(&bytes).unwrap();
        assert_eq!(pack_len(&bytes).unwrap(), Some(bytes.len() as u64));
        let texel_start = bytes.len() - 100;
        for n in 0..=bytes.len() {
            let p = &bytes[..n];
            assert!(
                pack_len(p).unwrap().is_none() == (n < 16 + 9 * 24),
                "table at {n}"
            );
            match Pack::read_partial(p).unwrap() {
                None => assert!(n < texel_start, "tables in at {n}"),
                Some(pack) => {
                    assert!(n >= texel_start - 15);
                    assert_eq!(pack.texels, &whole.texels[..n.saturating_sub(texel_start)]);
                    assert_eq!(pack.vertices, whole.vertices);
                    assert_eq!(pack.indices, whole.indices);
                    assert_eq!(pack.meta.index_count, 3);
                }
            }
        }
        assert_eq!(
            Pack::read_partial(&bytes).unwrap().unwrap().texels,
            whole.texels
        );
        assert!(Pack::read(&bytes[..bytes.len() - 1]).is_err());
        assert!(matches!(section_table(b"BSX"), Err(PackError::Magic)));
        assert!(matches!(section_table(b"BSENV\0\0\0\x02\0\0"), Ok(None)));
    }
}
