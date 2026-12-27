use crate::{class, AssetBundle, Error, ObjRef};

#[derive(Debug, Clone)]
pub struct TextureData {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: i64,
    pub mip_count: u32,
    /// m_ColorSpace 1: sRGB
    pub srgb: bool,
    pub filter: i64,
    pub wrap_u: i64,
    pub wrap_v: i64,
    pub aniso: i64,
    /// a Cubemap's 6 faces (+X -X +Y -Y +Z -Z, each with its mips); a Texture2DArray's slices
    /// likewise
    pub faces: u32,
    pub array: bool,
    /// a Texture3D's slices (each level holds all of its own); 0 for any other texture
    pub depth: u32,
    pub wrap_w: i64,
    /// row 0 = the image's bottom row
    pub data: Vec<u8>,
}

/// A Texture2DArray's / Texture3D's GraphicsFormat as (TextureFormat, sRGB)
pub fn graphics_texture_format(graphics_format: i64) -> Option<(i64, bool)> {
    Some(match graphics_format {
        3 => (3, true),
        7 => (3, false),
        4 => (4, true),
        8 => (4, false),
        69 => (7, false),
        96 => (10, true),
        97 => (10, false),
        100 => (12, true),
        101 => (12, false),
        108 => (25, true),
        109 => (25, false),
        _ => return None,
    })
}

pub fn texture_format_name(f: i64) -> &'static str {
    match f {
        1 => "Alpha8",
        2 => "ARGB4444",
        3 => "RGB24",
        4 => "RGBA32",
        5 => "ARGB32",
        7 => "RGB565",
        9 => "R16",
        10 => "DXT1",
        12 => "DXT5",
        13 => "RGBA4444",
        14 => "BGRA32",
        15 => "RHalf",
        16 => "RGHalf",
        17 => "RGBAHalf",
        18 => "RFloat",
        19 => "RGFloat",
        20 => "RGBAFloat",
        22 => "RGB9e5Float",
        24 => "BC6H",
        25 => "BC7",
        26 => "BC4",
        27 => "BC5",
        28 => "DXT1Crunched",
        29 => "DXT5Crunched",
        34 => "ETC_RGB4",
        41 => "EAC_R",
        43 => "EAC_RG",
        45 => "ETC2_RGB",
        46 => "ETC2_RGBA1",
        47 => "ETC2_RGBA8",
        48 => "ASTC_4x4",
        49 => "ASTC_5x5",
        50 => "ASTC_6x6",
        51 => "ASTC_8x8",
        52 => "ASTC_10x10",
        53 => "ASTC_12x12",
        54 => "ASTC_RGBA_4x4",
        55 => "ASTC_RGBA_5x5",
        56 => "ASTC_RGBA_6x6",
        57 => "ASTC_RGBA_8x8",
        58 => "ASTC_RGBA_10x10",
        59 => "ASTC_RGBA_12x12",
        62 => "RG16",
        63 => "R8",
        64 => "ETC_RGB4Crunched",
        65 => "ETC2_RGBA8Crunched",
        66 => "ASTC_HDR_4x4",
        72 => "RG32",
        _ => "?",
    }
}

impl TextureData {
    pub fn load(ab: &AssetBundle, r: ObjRef) -> Result<TextureData, Error> {
        let t = ab.read(r)?;
        let mut data = t.bytes("image data").to_vec();
        if data.is_empty() {
            if let Some(s) = t.get("m_StreamData").and_then(|si| ab.stream(si)) {
                data = s.to_vec();
            }
        }
        let ts = t.get("m_TextureSettings");
        let array = ab.class_of(r) == class::TEXTURE_2D_ARRAY;
        let volume = ab.class_of(r) == class::TEXTURE_3D;
        let (format, srgb) = if array || volume {
            let gf = t.int("m_Format");
            graphics_texture_format(gf).ok_or_else(|| {
                Error::Format(format!(
                    "{} {:?}: GraphicsFormat {gf} not uploaded",
                    class::name(ab.class_of(r)),
                    t.string("m_Name")
                ))
            })?
        } else {
            (t.int("m_TextureFormat"), t.int("m_ColorSpace") == 1)
        };
        Ok(TextureData {
            name: t.string("m_Name").to_string(),
            width: t.int("m_Width") as u32,
            height: t.int("m_Height") as u32,
            format,
            mip_count: t.int("m_MipCount").max(1) as u32,
            srgb,
            filter: ts.map(|s| s.int("m_FilterMode")).unwrap_or(1),
            wrap_u: ts.map(|s| s.int("m_WrapU")).unwrap_or(0),
            wrap_v: ts.map(|s| s.int("m_WrapV")).unwrap_or(0),
            wrap_w: ts.map(|s| s.int("m_WrapW")).unwrap_or(0),
            aniso: ts.map(|s| s.int("m_Aniso")).unwrap_or(1),
            faces: if ab.class_of(r) == class::CUBEMAP {
                t.int("m_ImageCount").max(1) as u32
            } else if array {
                t.int("m_Depth").max(1) as u32
            } else {
                1
            },
            array,
            depth: if volume {
                t.int("m_Depth").max(1) as u32
            } else {
                0
            },
            data,
        })
    }

    pub fn layout(&self) -> Option<(usize, u32)> {
        Some(match self.format {
            1 | 63 => (1, 1),
            2 | 7 | 13 | 9 | 15 | 62 => (2, 1),
            3 => (3, 1),
            4 | 5 | 14 | 16 | 18 => (4, 1),
            17 | 19 => (8, 1),
            20 => (16, 1),
            10 | 26 | 34 | 45 | 46 | 41 => (8, 4),
            12 | 24 | 25 | 27 | 47 | 43 | 48 | 54 => (16, 4),
            49 | 55 => (16, 5),
            50 | 56 => (16, 6),
            51 | 57 => (16, 8),
            52 | 58 => (16, 10),
            53 | 59 => (16, 12),
            _ => return None,
        })
    }

    pub fn level_size(&self, level: u32) -> Option<usize> {
        let (bs, bd) = self.layout()?;
        let w = (self.width >> level).max(1);
        let h = (self.height >> level).max(1);
        let bw = w.div_ceil(bd) as usize;
        let bh = h.div_ceil(bd) as usize;
        Some(bw * bh * bs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_formats() {
        assert_eq!(graphics_texture_format(3), Some((3, true)));
        assert_eq!(graphics_texture_format(96), Some((10, true)));
        assert_eq!(graphics_texture_format(109), Some((25, false)));
        assert_eq!(graphics_texture_format(69), Some((7, false)));
        assert_eq!(graphics_texture_format(52), None);
    }
}
