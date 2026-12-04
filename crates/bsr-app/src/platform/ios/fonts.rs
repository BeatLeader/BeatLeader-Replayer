use std::ffi::c_void;
use std::path::{Path, PathBuf};

use crate::platform::unix::map_file;

mod core_text {
    use std::ffi::c_void;
    #[link(name = "CoreText", kind = "framework")]
    extern "C" {
        pub(super) static kCTFontURLAttribute: *const c_void;
        pub(super) fn CTFontCreateUIFontForLanguage(
            ui_type: u32,
            size: f64,
            language: *const c_void,
        ) -> *const c_void;
        pub(super) fn CTFontCreateWithName(
            name: *const c_void,
            size: f64,
            matrix: *const c_void,
        ) -> *const c_void;
        pub(super) fn CTFontCopyAttribute(
            font: *const c_void,
            attribute: *const c_void,
        ) -> *const c_void;
        pub(super) fn CTFontCopyPostScriptName(font: *const c_void) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        pub(super) fn CFStringCreateWithBytes(
            alloc: *const c_void,
            bytes: *const u8,
            len: isize,
            encoding: u32,
            external: u8,
        ) -> *const c_void;
        pub(super) fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut u8,
            size: isize,
            encoding: u32,
        ) -> u8;
        pub(super) fn CFURLGetFileSystemRepresentation(
            url: *const c_void,
            resolve: u8,
            buffer: *mut u8,
            max: isize,
        ) -> u8;
        pub(super) fn CFRelease(object: *const c_void);
    }
    pub(super) const UTF8: u32 = 0x0800_0100;
    pub(super) const UI_FONT_SYSTEM: u32 = 2;
    pub(super) const UI_FONT_EMPHASIZED_SYSTEM: u32 = 3;
}

/// A C string written by a CoreFoundation call into a buffer of `capacity` bytes.
fn c_string(capacity: usize, write: impl FnOnce(*mut u8, isize) -> bool) -> Option<String> {
    let mut buffer = vec![0u8; capacity];
    if !write(buffer.as_mut_ptr(), buffer.len() as isize) {
        return None;
    }
    let len = buffer.iter().position(|&b| b == 0).unwrap_or(0);
    Some(String::from_utf8_lossy(&buffer[..len]).into_owned())
}

/// A CoreText font's file and PostScript name; the font is released here.
fn font_file_of(font: *const c_void) -> Option<(PathBuf, String)> {
    if font.is_null() {
        return None;
    }
    // SAFETY: a CTFont created by the caller (released here); the copied attribute / name are released after their read
    unsafe {
        let url = core_text::CTFontCopyAttribute(font, core_text::kCTFontURLAttribute);
        let name = core_text::CTFontCopyPostScriptName(font);
        let mut path = None;
        if !url.is_null() {
            path = c_string(4096, |buffer, max| {
                core_text::CFURLGetFileSystemRepresentation(url, 1, buffer, max) != 0
            })
            .map(PathBuf::from);
            core_text::CFRelease(url);
        }
        let mut postscript_name = String::new();
        if !name.is_null() {
            postscript_name = c_string(512, |buffer, size| {
                core_text::CFStringGetCString(name, buffer, size, core_text::UTF8) != 0
            })
            .unwrap_or_default();
            core_text::CFRelease(name);
        }
        core_text::CFRelease(font);
        path.map(|p| (p, postscript_name))
    }
}

/// The system UI font's file and PostScript name (`bold`: the emphasized one).
fn system_font_file(bold: bool) -> Option<(PathBuf, String)> {
    let ui_type = if bold {
        core_text::UI_FONT_EMPHASIZED_SYSTEM
    } else {
        core_text::UI_FONT_SYSTEM
    };
    // SAFETY: a new CTFont (no language: the user's), released by font_file_of
    font_file_of(unsafe {
        core_text::CTFontCreateUIFontForLanguage(ui_type, 13.0, std::ptr::null())
    })
}

/// None when CoreText gave another font instead (it never fails: a missing name falls back to a default face).
fn named_font_file(postscript_name: &str) -> Option<PathBuf> {
    // SAFETY: a CFString made from the UTF-8 bytes (released after the font is made), a new CTFont released by
    // font_file_of
    let font = unsafe {
        let name = core_text::CFStringCreateWithBytes(
            std::ptr::null(),
            postscript_name.as_ptr(),
            postscript_name.len() as isize,
            core_text::UTF8,
            0,
        );
        if name.is_null() {
            return None;
        }
        let font = core_text::CTFontCreateWithName(name, 13.0, std::ptr::null());
        core_text::CFRelease(name);
        font
    };
    font_file_of(font)
        .filter(|(_, got)| got == postscript_name)
        .map(|(path, _)| path)
}

struct FontBytes<'a>(&'a [u8]);

impl FontBytes<'_> {
    fn u16_at(&self, offset: usize) -> Option<usize> {
        self.0
            .get(offset..offset + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
    }

    fn u32_at(&self, offset: usize) -> Option<usize> {
        self.0
            .get(offset..offset + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }

    fn is_collection(&self) -> bool {
        self.0.get(0..4) == Some(b"ttcf")
    }

    /// The face of the file whose PostScript name (the name table's id 6) is `postscript_name`: 0 for a single font,
    /// the collection's index in a .ttc (iOS keeps PingFang, Hiragino and SF's faces in collections).
    fn face_index(&self, postscript_name: &str) -> Option<u32> {
        let faces: Vec<usize> = if self.is_collection() {
            (0..self.u32_at(8)?)
                .filter_map(|i| self.u32_at(12 + 4 * i))
                .collect()
        } else {
            vec![0]
        };
        for (index, &at) in faces.iter().enumerate() {
            let tables = self.u16_at(at + 4)?;
            let Some(name) = (0..tables)
                .map(|t| at + 12 + 16 * t)
                .find(|&record| self.0.get(record..record + 4) == Some(b"name"))
                .and_then(|record| self.u32_at(record + 8))
            else {
                continue;
            };
            let (count, strings) = (self.u16_at(name + 2)?, name + self.u16_at(name + 4)?);
            for k in 0..count {
                let record = name + 6 + 12 * k;
                let (platform, id, len, offset) = (
                    self.u16_at(record)?,
                    self.u16_at(record + 6)?,
                    self.u16_at(record + 8)?,
                    self.u16_at(record + 10)?,
                );
                if id != 6 {
                    continue;
                }
                let Some(raw) = self.0.get(strings + offset..strings + offset + len) else {
                    continue;
                };
                let text = if platform == 3 || platform == 0 {
                    String::from_utf16_lossy(
                        &raw.chunks_exact(2)
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    raw.iter().map(|&c| c as char).collect()
                };
                if text == postscript_name {
                    return Some(index as u32);
                }
            }
        }
        None
    }

    /// Whether face `index` has outlines egui draws (`glyf`, `CFF ` or `CFF2`): iOS 26's PingFang has only Apple's
    /// `hvgl` outlines, which egui (picking fallbacks by character map alone) draws as nothing.
    fn has_outlines(&self, index: u32) -> bool {
        let at = if self.is_collection() {
            match self.u32_at(8) {
                Some(n) if (index as usize) < n => self.u32_at(12 + 4 * index as usize),
                _ => None,
            }
        } else {
            Some(0)
        };
        let Some((at, tables)) = at.and_then(|a| Some((a, self.u16_at(a + 4)?))) else {
            return false;
        };
        (0..tables).any(|t| {
            matches!(
                self.0.get(at + 12 + 16 * t..at + 16 + 16 * t),
                Some(b"glyf" | b"CFF " | b"CFF2")
            )
        })
    }
}

fn mapped(path: &Path) -> Result<std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>, String> {
    map_file(path).ok_or_else(|| format!("{}: not readable", path.display()))
}

/// The system font as CoreText names it, the face found by its PostScript name; a variable SF at 400 / 600 / 700 of its
/// `wght` axis, unless the emphasized system font is another file (then that one is the semibold and bold).
pub(crate) fn system_fonts() -> Result<[egui::FontData; 3], String> {
    let (path, name) =
        system_font_file(false).ok_or("CoreText gave no file for the system font")?;
    let blob = mapped(&path)?;
    let index = FontBytes(AsRef::<[u8]>::as_ref(&*blob))
        .face_index(&name)
        .unwrap_or(0);
    let bold = system_font_file(true);
    println!(
        "{}",
        serde_json::json!({"event": "fontsIos", "regular": [path.display().to_string(), name, index], "emphasized": bold.as_ref().map(|(p, n)| [p.display().to_string(), n.clone()])})
    );
    let at = |weight: f32| {
        let coords = egui::epaint::text::VariationCoords::new([(b"wght", weight), (b"opsz", 17.0)]);
        egui::FontData::from_blob(blob.clone(), index).tweak(egui::FontTweak {
            coords,
            ..Default::default()
        })
    };
    match bold {
        // the simulators' SF is one variable file (SFUI.ttf) with named instances: its axis then
        Some((bold_path, bold_name)) if bold_path != path => {
            let bold_blob = mapped(&bold_path)?;
            let bold_index = FontBytes(AsRef::<[u8]>::as_ref(&*bold_blob))
                .face_index(&bold_name)
                .unwrap_or(0);
            let bold_font = egui::FontData::from_blob(bold_blob.clone(), bold_index);
            Ok([
                at(400.0),
                egui::FontData::from_blob(bold_blob, bold_index),
                bold_font,
            ])
        }
        _ => Ok([at(400.0), at(600.0), at(700.0)]),
    }
}

/// By PostScript name through CoreText (iOS keeps them in collections). A face without outlines egui can draw (iOS
/// 26's PingFang) is left out: its characters would draw as nothing instead of falling through. iOS 26 has no such
/// Chinese font: hanzi outside Hiragino's and Apple SD Gothic Neo's sets show boxes.
pub(crate) fn fallback_fonts() -> Vec<(&'static str, egui::FontData)> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    let mut skipped = Vec::new();
    for (name, postscript_name) in [
        ("cjk-zh", "PingFangSC-Regular"),
        ("cjk-ja", "HiraginoSans-W3"),
        ("cjk-ko", "AppleSDGothicNeo-Regular"),
        ("math", "STIXTwoMath-Regular"),
    ] {
        let Some(path) = named_font_file(postscript_name) else {
            continue;
        };
        if let Some(blob) = map_file(&path) {
            let bytes = FontBytes(AsRef::<[u8]>::as_ref(&*blob));
            let index = bytes.face_index(postscript_name).unwrap_or(0);
            if !bytes.has_outlines(index) {
                skipped.push(format!(
                    "{name}: {postscript_name} ({}, {index}): no glyf / CFF outlines",
                    path.display()
                ));
                continue;
            }
            seen.push(format!(
                "{name}: {postscript_name} ({}, {index})",
                path.display()
            ));
            out.push((name, egui::FontData::from_blob(blob, index)));
        }
    }
    println!(
        "{}",
        serde_json::json!({"event": "fontsIosFallbacks", "fonts": seen, "skipped": skipped})
    );
    out
}
