//! web/assets/characteristics/*.svg as alpha masks (OUT_DIR/characteristics.rs), fitted and centred in squares, and the
//! BeatLeader Replays logo as path segments (OUT_DIR/logo.rs).

use std::path::{Path, PathBuf};

use resvg::usvg::tiny_skia_path::{PathSegment, Point};
use resvg::usvg::{Group, Node, Options, Tree};

const ICON_PX: u32 = 96;

/// beatleader-website public/assets/replays.svg (viewBox 0 0 268.68 253.86): the ring, then the two chevrons.
const LOGO: [&str; 3] = [
    "M202.46,53.79a6,6,0,0,1,6,6V194.11a6,6,0,0,1-6,6H68.09a6,6,0,0,1-6-6V59.75a6,6,0,0,1,6-6H202.46m0-13H68.09a19,19,0,0,0-19,19V194.11a19,19,0,0,0,19,19H202.46a19,19,0,0,0,19-19V59.75a19,19,0,0,0-19-19Z",
    "M119.8,83.84H118c-2.75,0-5.16,1-5.86,2.42l-18.91,38.5a7,7,0,0,0,0,6.34l18.91,38.5c.7,1.43,3.11,2.42,5.86,2.42h2.81c3.48,0,6.3-1.86,6.3-4.16V88.65C127.09,86,123.83,83.84,119.8,83.84Z",
    "M166.82,83.84H165c-2.75,0-5.16,1-5.86,2.42l-18.91,38.5a7,7,0,0,0,0,6.34l18.91,38.5c.7,1.43,3.11,2.42,5.86,2.42h2.81c3.48,0,6.29-1.86,6.29-4.16V88.65C174.1,86,170.84,83.84,166.82,83.84Z",
];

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
    std::fs::write(out_dir.join("logo.rs"), logo_segments()).unwrap();
}

fn alpha_mask(path: &Path) -> Vec<u8> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let tree = Tree::from_str(&text, &Options::default())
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

fn logo_segments() -> String {
    let paths: String = LOGO.iter().map(|d| format!(r#"<path d="{d}"/>"#)).collect();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="268.68" height="253.86" viewBox="0 0 268.68 253.86">{paths}</svg>"#
    );
    let tree = Tree::from_str(&svg, &Options::default()).expect("the logo");
    let mut code = String::from("const LOGO: &[Segment] = &[\n");
    push_group(tree.root(), &mut code);
    code + "];\n"
}

fn push_group(group: &Group, code: &mut String) {
    for node in group.children() {
        match node {
            Node::Group(group) => push_group(group, code),
            Node::Path(path) => {
                let transform = path.abs_transform();
                let map = |mut point| {
                    transform.map_point(&mut point);
                    format!("{:?}, {:?}", point.x, point.y)
                };
                let mut last = Point::zero();
                for segment in path.data().segments() {
                    *code += &match segment {
                        PathSegment::MoveTo(p) => format!("    Segment::Move({}),\n", map(p)),
                        PathSegment::LineTo(p) => format!("    Segment::Line({}),\n", map(p)),
                        // as the cubic it is
                        PathSegment::QuadTo(p1, p) => format!(
                            "    Segment::Cubic({}, {}, {}),\n",
                            map(toward(last, p1)),
                            map(toward(p, p1)),
                            map(p)
                        ),
                        PathSegment::CubicTo(p1, p2, p) => format!(
                            "    Segment::Cubic({}, {}, {}),\n",
                            map(p1),
                            map(p2),
                            map(p)
                        ),
                        PathSegment::Close => "    Segment::Close,\n".to_owned(),
                    };
                    last = match segment {
                        PathSegment::MoveTo(p)
                        | PathSegment::LineTo(p)
                        | PathSegment::QuadTo(_, p)
                        | PathSegment::CubicTo(_, _, p) => p,
                        PathSegment::Close => last,
                    };
                }
            }
            _ => {}
        }
    }
}

/// Two thirds of the way from `from` to `to`: a quadratic's control point as a cubic's.
fn toward(from: Point, to: Point) -> Point {
    Point::from_xy(
        from.x + (to.x - from.x) * 2.0 / 3.0,
        from.y + (to.y - from.y) * 2.0 / 3.0,
    )
}
