//! web/assets/characteristics/*.svg as alpha masks (OUT_DIR/characteristics.rs), fitted and centred in squares.

use std::path::{Path, PathBuf};

const ICON_PX: u32 = 96;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/assets/characteristics");
    println!("cargo:rerun-if-changed={}", dir.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("svg"))
        })
        .collect();
    files.sort();
    let mut table =
        format!("const ICON_PX: u32 = {ICON_PX};\n\nconst ICONS: &[(&str, &[u8])] = &[\n");
    for path in files {
        let stem = path.file_stem().unwrap().to_string_lossy().to_lowercase();
        let file = out_dir.join(format!("characteristic-{stem}.a8"));
        std::fs::write(&file, alpha_mask(&path)).unwrap();
        table += &format!(
            "    ({stem:?}, include_bytes!({:?}).as_slice()),\n",
            file.display().to_string()
        );
    }
    table += "];\n";
    std::fs::write(out_dir.join("characteristics.rs"), table).unwrap();
}

fn alpha_mask(path: &Path) -> Vec<u8> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = resvg::usvg::Tree::from_str(&text, &resvg::usvg::Options::default())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let size = tree.size();
    let px = ICON_PX as f32;
    let scale = (px / size.width()).min(px / size.height());
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(
        (px - size.width() * scale) / 2.0,
        (px - size.height() * scale) / 2.0,
    );
    let mut pixmap = resvg::tiny_skia::Pixmap::new(ICON_PX, ICON_PX).unwrap();
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    pixmap.pixels().iter().map(|pixel| pixel.alpha()).collect()
}
