//! web/assets/characteristics/*.svg as alpha masks (OUT_DIR/characteristics.rs), fitted and centred in squares, and the
//! BeatLeader Replays logo, the cards' icons and BLReplay.svg's arrows as path segments (OUT_DIR/logo.rs).

use std::path::{Path, PathBuf};

use resvg::usvg::tiny_skia_path::{PathSegment, Point};
use resvg::usvg::{Group, Node, Options, Tree};

const ICON_PX: u32 = 96;

/// beatleader-website public/assets/replays.svg (viewBox 0 0 268.68 253.86): the ring, then the two chevrons.
const LOGO_RING: &str =
    "M202.46,53.79a6,6,0,0,1,6,6V194.11a6,6,0,0,1-6,6H68.09a6,6,0,0,1-6-6V59.75a6,6,0,0,1,6-6H202.46m0-13H68.09a19,19,0,0,0-19,19V194.11a19,19,0,0,0,19,19H202.46a19,19,0,0,0,19-19V59.75a19,19,0,0,0-19-19Z";
const LOGO_CHEVRONS: [&str; 2] = [
    "M119.8,83.84H118c-2.75,0-5.16,1-5.86,2.42l-18.91,38.5a7,7,0,0,0,0,6.34l18.91,38.5c.7,1.43,3.11,2.42,5.86,2.42h2.81c3.48,0,6.3-1.86,6.3-4.16V88.65C127.09,86,123.83,83.84,119.8,83.84Z",
    "M166.82,83.84H165c-2.75,0-5.16,1-5.86,2.42l-18.91,38.5a7,7,0,0,0,0,6.34l18.91,38.5c.7,1.43,3.11,2.42,5.86,2.42h2.81c3.48,0,6.29-1.86,6.29-4.16V88.65C174.1,86,170.84,83.84,166.82,83.84Z",
];

/// The cards' icons (beatleader-server docs/preview-v2-kit.js) as (name, viewBox, SVG content); the map icon is the
/// website's Maps navigation icon.
const ICON_SHAPES: [(&str, &str, &str); 5] = [
    ("PLAY", "0 0 16 16", r#"<path d="M4 2.2v11.6L13.6 8z"/>"#),
    (
        "LIST",
        "0 0 16 16",
        r#"<path d="M1 2.5h9v2H1zM1 6.5h9v2H1zM1 10.5h6v2H1zM10 9v6.2l5.4-3.1z"/>"#,
    ),
    (
        "EYE",
        "0 0 16 16",
        r#"<path d="M8 3C4.4 3 1.6 5.3.4 8c1.2 2.7 4 5 7.6 5s6.4-2.3 7.6-5C14.4 5.3 11.6 3 8 3zm0 8.3A3.3 3.3 0 1 1 8 4.7a3.3 3.3 0 0 1 0 6.6zm0-5A1.7 1.7 0 1 0 8 9.7 1.7 1.7 0 0 0 8 6.3z"/>"#,
    ),
    (
        "DOT",
        "0 0 16 16",
        r#"<path d="M8 3.5a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9z"/>"#,
    ),
    (
        "MAP",
        "0 -0.000021333333336315263 256 242.00004266666667",
        r#"<g transform="matrix(1.1048905253 0 0 1.1048905253 129.000001 121)"><path transform="translate(-129.4592048269, -121.9449386269)" d="M 45.000389 178.985321 C 45.00045 137.992767 45.189491 97.496063 44.861656 57.003548 C 44.784096 47.424049 54.241299 37.780491 64.001831 37.855831 C 107.327415 38.19025 150.658096 38.15852 193.98439 37.873428 C 203.12883 37.813251 212.811661 45.977306 212.993591 55.486298 C 213.339569 73.568573 213.811829 91.650421 213.935333 109.734474 C 214.098083 133.563858 214.114029 157.39653 213.883713 181.224792 C 213.821442 187.665894 213.30394 194.314758 208.5121 199.491562 C 205.003296 203.282211 201.02977 206.04187 195.477585 206.03447 C 151.149612 205.975357 106.821526 206.00708 62.493473 205.996414 C 53.822044 205.994339 45.304428 197.709274 45.017761 188.980713 C 44.913883 185.817917 45.000626 182.64888 45.000389 178.985321 M 61.998081 74.501007 C 61.998142 110.818878 62.069172 147.13707 61.905449 183.454208 C 61.885727 187.828964 63.081978 189.114273 67.51033 189.096863 C 108.492271 188.935852 149.475342 188.938278 190.457321 189.094498 C 194.831314 189.11116 196.114288 187.925613 196.096756 183.494614 C 195.934601 142.51268 195.937805 101.52961 196.09346 60.547623 C 196.110046 56.177303 194.930069 54.872513 190.494385 54.900955 C 161.174728 55.088959 131.853287 54.998047 102.532417 54.998112 C 90.537514 54.998138 78.541191 55.101215 66.548607 54.934402 C 63.07354 54.886063 61.755344 55.97451 61.939281 59.510906 C 62.181255 64.162987 61.998314 68.837181 61.998081 74.501007 z"/></g><g transform="matrix(1.1048905253 0 0 1.1048905253 127.9964442239 91.1615548049)"><path transform="translate(-128.5509186636, -94.9391452814)" d="M 90.715462 98.248207 C 88.056625 96.918488 85.791435 95.59008 83.360916 94.727562 C 76.309387 92.225159 74.808846 84.376251 79.059593 77.598518 C 80.176155 75.818184 83.098114 74.17614 85.203873 74.160065 C 114.335274 73.937668 143.469437 73.941101 172.600922 74.158386 C 174.653503 74.173698 177.382858 75.808907 178.605759 77.535141 C 182.406235 82.899879 179.884796 91.398643 173.976761 94.333504 C 160.161194 101.196495 146.240448 107.852715 132.522049 114.903503 C 127.989937 117.232849 124.640701 114.898148 121.093513 113.207054 C 111.019943 108.404556 101.046471 103.392128 90.715462 98.248207 z"/></g>"#,
    ),
];

/// BLReplay.svg's arrows (the new Replays logo, viewBox 0 0 1080 1080).
const BLREPLAY_ARROWS: &str = "M721.13 272.776c12.15 0 22 9.849 22 22v490.448c0 12.151-9.85 22-22 22h-31.663a22 22 0 0 1-19.826-12.464L551.7 549.535a22 22 0 0 1 0-19.07L669.641 285.24a22 22 0 0 1 19.826-12.464zm-262.656 0c12.15 0 22 9.849 22 22v490.448c0 12.151-9.85 22-22 22h-31.663a22 22 0 0 1-19.826-12.464L289.044 549.535a22 22 0 0 1 0-19.07L406.985 285.24a22 22 0 0 1 19.826-12.464z";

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
    std::fs::write(out_dir.join("logo.rs"), shape_segments()).unwrap();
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

fn shape_segments() -> String {
    let logo = |paths: &[&str]| {
        paths
            .iter()
            .map(|d| format!(r#"<path d="{d}"/>"#))
            .collect::<String>()
    };
    let mut code = segments("LOGO_RING", "0 0 268.68 253.86", &logo(&[LOGO_RING]));
    code += &segments("LOGO_CHEVRONS", "0 0 268.68 253.86", &logo(&LOGO_CHEVRONS));
    code += &segments(
        "BLREPLAY_ARROWS",
        "0 0 1080 1080",
        &logo(&[BLREPLAY_ARROWS]),
    );
    for (name, view_box, content) in ICON_SHAPES {
        code += &segments(name, view_box, content);
        let numbers: Vec<String> = view_box
            .split_whitespace()
            .map(|number| format!("{:?}", number.parse::<f32>().unwrap()))
            .collect();
        code += &format!(
            "const {name}_VIEW_BOX: [f32; 4] = [{}];\n",
            numbers.join(", ")
        );
    }
    code
}

/// `content` in the user units of `view_box` (its origin at 0, 0), as a const array of segments.
fn segments(name: &str, view_box: &str, content: &str) -> String {
    let size: Vec<&str> = view_box.split(' ').skip(2).collect();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{view_box}">{content}</svg>"#,
        size[0], size[1]
    );
    let tree = Tree::from_str(&svg, &Options::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut code = format!("const {name}: &[Segment] = &[\n");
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
