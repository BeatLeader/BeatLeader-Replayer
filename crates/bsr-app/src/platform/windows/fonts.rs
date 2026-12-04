use std::path::PathBuf;

fn fonts_folder() -> PathBuf {
    std::env::var_os("WINDIR")
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("Fonts")
}

/// Segoe UI's three files.
pub(crate) fn system_fonts() -> Result<[egui::FontData; 3], String> {
    let dir = fonts_folder();
    let read = |name: &str| {
        std::fs::read(dir.join(name))
            .map(egui::FontData::from_owned)
            .map_err(|e| format!("{}: {e}", dir.join(name).display()))
    };
    Ok([
        read("segoeui.ttf")?,
        read("seguisb.ttf")?,
        read("segoeuib.ttf")?,
    ])
}

/// Each one that exists, read from the system at run time, never shipped (their licences).
pub(crate) fn fallback_fonts() -> Vec<(&'static str, egui::FontData)> {
    let dir = fonts_folder();
    let mut out = Vec::new();
    for (name, file, index) in [
        ("cjk-zh", "msyh.ttc", 1u32),
        ("cjk-ja", "YuGothM.ttc", 0),
        ("cjk-ko", "malgun.ttf", 0),
        ("symbols", "seguisym.ttf", 0),
    ] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            out.push((name, data));
        }
    }
    if !out.iter().any(|f| f.0.starts_with("cjk")) {
        eprintln!("the UI: no CJK font in {} (msyh.ttc, YuGothM.ttc, malgun.ttf): Chinese / Japanese / Korean text shows boxes", dir.display());
    }
    out
}
