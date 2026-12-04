use std::path::{Path, PathBuf};

use crate::platform::unix::map_file;

/// fontconfig's best match for a pattern (fc-match).
struct FontMatch {
    file: PathBuf,
    /// A variable font's named instance in the high 16 bits.
    index: u32,
    family: String,
    languages: String,
}

impl FontMatch {
    fn face_index(&self) -> u32 {
        self.index & 0xffff
    }

    fn same_face(&self, other: &FontMatch) -> bool {
        self.file == other.file && self.face_index() == other.face_index()
    }
}

fn font_match(pattern: &str) -> Option<FontMatch> {
    let out = std::process::Command::new("fc-match")
        .arg("-f")
        .arg("%{file}\\n%{index}\\n%{family[0]}\\n%{lang}\\n")
        .arg(pattern)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines = text.split('\n');
    let file = PathBuf::from(lines.next()?.trim());
    let index = lines.next()?.trim().parse::<u32>().ok()?;
    let family = lines.next().unwrap_or("").trim().to_owned();
    let languages = lines.next().unwrap_or("").trim().to_owned();
    file.is_file().then_some(FontMatch {
        file,
        index,
        family,
        languages,
    })
}

fn existing_file(path: &str) -> Option<PathBuf> {
    Some(PathBuf::from(path)).filter(|p| p.is_file())
}

fn font_data(path: &Path, face_index: u32) -> Result<egui::FontData, String> {
    map_file(path)
        .map(|blob| egui::FontData::from_blob(blob, face_index))
        .ok_or_else(|| format!("{}: not readable", path.display()))
}

fn at_weight(path: &Path, face_index: u32, weight: f32) -> Result<egui::FontData, String> {
    let coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
    Ok(font_data(path, face_index)?.tweak(egui::FontTweak {
        coords,
        ..Default::default()
    }))
}

/// The desktop's sans-serif as fontconfig resolves it (one variable file: its `wght` axis), else DejaVu Sans, Noto Sans
/// or Liberation Sans from the usual folders of Debian, Fedora, Arch and openSUSE.
pub(crate) fn system_fonts() -> Result<[egui::FontData; 3], String> {
    let found: Vec<_> = [80, 180, 200]
        .iter()
        .map(|weight| font_match(&format!("sans-serif:weight={weight}")))
        .collect();
    if let [Some(regular), Some(semibold), Some(bold)] = &found[..] {
        let described =
            |m: &FontMatch| serde_json::json!([m.file.display().to_string(), m.index, m.family]);
        println!(
            "{}",
            serde_json::json!({"event": "fontsLinux", "via": "fc-match", "regular": described(regular), "semibold": described(semibold), "bold": described(bold)})
        );
        if regular.same_face(bold) {
            let (file, face) = (&regular.file, regular.face_index());
            return Ok([
                at_weight(file, face, 400.0)?,
                at_weight(file, face, 600.0)?,
                at_weight(file, face, 700.0)?,
            ]);
        }
        return Ok([
            font_data(&regular.file, regular.face_index())?,
            font_data(&semibold.file, semibold.face_index())?,
            font_data(&bold.file, bold.face_index())?,
        ]);
    }
    for dir in [
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/dejavu",
        "/usr/share/fonts/TTF",
        "/usr/share/fonts/truetype",
    ] {
        let dir = Path::new(dir);
        if let (Some(regular), Some(bold)) = (
            existing_file(&dir.join("DejaVuSans.ttf").to_string_lossy()),
            existing_file(&dir.join("DejaVuSans-Bold.ttf").to_string_lossy()),
        ) {
            println!(
                "{}",
                serde_json::json!({"event": "fontsLinux", "via": "files", "regular": regular.display().to_string(), "bold": bold.display().to_string()})
            );
            return Ok([
                font_data(&regular, 0)?,
                font_data(&bold, 0)?,
                font_data(&bold, 0)?,
            ]);
        }
    }
    for (regular, semibold, bold) in [
        (
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
            "/usr/share/fonts/google-noto/NotoSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
        ),
    ] {
        if let (Some(regular), Some(bold)) = (existing_file(regular), existing_file(bold)) {
            let semibold = existing_file(semibold).unwrap_or_else(|| bold.clone());
            println!(
                "{}",
                serde_json::json!({"event": "fontsLinux", "via": "files", "regular": regular.display().to_string(), "semibold": semibold.display().to_string(), "bold": bold.display().to_string()})
            );
            return Ok([
                font_data(&regular, 0)?,
                font_data(&semibold, 0)?,
                font_data(&bold, 0)?,
            ]);
        }
    }
    Err("no system font: fontconfig's fc-match found no sans-serif font and none of DejaVu Sans / Noto Sans / Liberation Sans is installed".into())
}

/// fontconfig's choice per language when it covers the language and is not the UI's own font; DejaVu Sans for symbols.
pub(crate) fn fallback_fonts() -> Vec<(&'static str, egui::FontData)> {
    let regular = font_match("sans-serif:weight=80");
    let mut fonts = Vec::new();
    let mut seen = Vec::new();
    for (name, language) in [("cjk-zh", "zh-cn"), ("cjk-ja", "ja"), ("cjk-ko", "ko")] {
        let Some(found) = font_match(&format!("sans-serif:lang={language}")) else {
            continue;
        };
        let covers = found.languages.split('|').any(|l| l == language);
        let is_regular = regular
            .as_ref()
            .is_some_and(|r| r.file == found.file && r.index == found.index);
        if !covers || is_regular {
            continue;
        }
        if let Some(blob) = map_file(&found.file) {
            seen.push(format!(
                "{name}: {} ({}, {})",
                found.family,
                found.file.display(),
                found.index
            ));
            fonts.push((name, egui::FontData::from_blob(blob, found.face_index())));
        }
    }
    if let Some(symbols) = font_match("DejaVu Sans")
        .filter(|f| f.family == "DejaVu Sans" && regular.as_ref().is_none_or(|r| r.file != f.file))
    {
        if let Some(blob) = map_file(&symbols.file) {
            seen.push(format!(
                "symbols: {} ({})",
                symbols.family,
                symbols.file.display()
            ));
            fonts.push((
                "symbols",
                egui::FontData::from_blob(blob, symbols.face_index()),
            ));
        }
    }
    println!(
        "{}",
        serde_json::json!({"event": "fontsLinuxFallbacks", "fonts": seen})
    );
    if !fonts.iter().any(|f| f.0.starts_with("cjk")) {
        eprintln!("the UI: fontconfig has no Chinese / Japanese / Korean font (e.g. Noto Sans CJK: fonts-noto-cjk, google-noto-sans-cjk-fonts, noto-fonts-cjk): such text shows boxes");
    }
    fonts
}
