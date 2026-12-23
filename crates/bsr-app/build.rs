//! Embeds the page's country flags (OUT_DIR/flags.rs), rasterized map-type icons and BeatLeader logo
//! (OUT_DIR/svg_icons.rs), the characteristics' icon masks (OUT_DIR/characteristics.rs) and the classic stage's pack
//! (OUT_DIR/classic.bsenv.gz). On Windows MSVC, writes the exe's icon and version resource as a .res file for the
//! linker (no rc.exe).

fn main() {
    country_flags();
    svg_icons();
    characteristic_icons();
    classic_pack();
    windows_icon();
}

fn classic_pack() {
    let assets = bsr_classic::assets();
    println!("cargo:rerun-if-changed={}", assets.display());
    let pack = bsr_classic::gzip(&bsr_classic::build(&assets));
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("classic.bsenv.gz");
    std::fs::write(dest, pack).unwrap();
}

/// web/assets/flags/*.png by lowercase name, sorted.
fn country_flags() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/assets/flags");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut names: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&dir)
        .map(|r| {
            r.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    let stem = p.file_stem()?.to_str()?.to_lowercase();
                    (p.extension()?.to_str()?.eq_ignore_ascii_case("png")
                        && stem
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
                    .then_some((stem, p))
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let mut out = String::from("[\n");
    for (stem, p) in &names {
        out += &format!(
            "    ({stem:?}, include_bytes!({:?}).as_slice()),\n",
            p.display().to_string()
        );
    }
    out += "]\n";
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("flags.rs");
    std::fs::write(dest, out).unwrap();
}

/// The SVG with its `@media (prefers-color-scheme: dark)` rules unwrapped, which usvg skips: the song card is
/// `color-scheme: dark`, and an SVG image takes its embedding element's scheme.
fn dark_scheme(svg: &str) -> String {
    let mut out = svg.to_owned();
    let mut from = 0;
    while let Some(found) = out[from..].find("@media") {
        let at = from + found;
        let Some(open) = out[at..].find('{').map(|i| at + i) else {
            break;
        };
        let condition: String = out[at + "@media".len()..open]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let mut depth = 0;
        let close = out[open..].char_indices().find_map(|(i, c)| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            (depth == 0).then_some(open + i)
        });
        let Some(close) = close else {
            break;
        };
        if condition == "(prefers-color-scheme:dark)" {
            out = format!(
                "{}{}{}",
                &out[..at],
                &out[open + 1..close],
                &out[close + 1..]
            );
        }
        from = at + 1;
    }
    out
}

/// web/assets/maptypes/*.svg and the BeatLeader logo, by lowercase name.
fn svg_icons() {
    const ICON_PX: u32 = 48;
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/assets");
    let dir = web.join("maptypes");
    let logo = web.join("logos/beatleader.svg");
    let favicon = web.join("img/favicon.svg");
    println!("cargo:rerun-if-changed={}", dir.display());
    println!("cargo:rerun-if-changed={}", logo.display());
    println!("cargo:rerun-if-changed={}", favicon.display());
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut files: Vec<(std::path::PathBuf, bool)> = std::fs::read_dir(&dir)
        .map(|r| {
            r.flatten()
                .map(|e| (e.path(), false))
                .filter(|(p, _)| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg")))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.push((logo, true));
    files.push((favicon, true));
    let mut table = String::from("[\n");
    for (p, dark) in files {
        let stem = p.file_stem().unwrap().to_string_lossy().to_lowercase();
        let file = out_dir.join(format!("svg-{stem}.rgba"));
        std::fs::write(&file, render_svg(&p, ICON_PX, dark).take()).unwrap();
        table += &format!(
            "    ({stem:?}, {ICON_PX}, {ICON_PX}, include_bytes!({:?}).as_slice()),\n",
            file.display().to_string()
        );
    }
    table += "]\n";
    std::fs::write(out_dir.join("svg_icons.rs"), table).unwrap();
}

/// web/assets/characteristics/*.svg as alpha masks (the page draws them as CSS masks), fitted and centred in MASK_PX
/// squares.
fn characteristic_icons() {
    const MASK_PX: u32 = 96;
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/assets/characteristics");
    println!("cargo:rerun-if-changed={}", dir.display());
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("svg")))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut table = String::from("[\n");
    for p in files {
        let stem = p.file_stem().unwrap().to_string_lossy().to_lowercase();
        let alpha: Vec<u8> = render_svg(&p, MASK_PX, false)
            .pixels()
            .iter()
            .map(|pixel| pixel.alpha())
            .collect();
        let file = out_dir.join(format!("characteristic-{stem}.a8"));
        std::fs::write(&file, alpha).unwrap();
        table += &format!(
            "    ({stem:?}, {MASK_PX}, include_bytes!({:?}).as_slice()),\n",
            file.display().to_string()
        );
    }
    table += "]\n";
    std::fs::write(out_dir.join("characteristics.rs"), table).unwrap();
}

/// Fitted and centred in a `px` square (CSS `contain`), premultiplied RGBA.
fn render_svg(path: &std::path::Path, px: u32, dark: bool) -> resvg::tiny_skia::Pixmap {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let text = if dark { dark_scheme(&text) } else { text };
    let tree = resvg::usvg::Tree::from_str(&text, &resvg::usvg::Options::default())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let size = tree.size();
    let scale = (px as f32 / size.width()).min(px as f32 / size.height());
    let (tx, ty) = (
        (px as f32 - size.width() * scale) / 2.0,
        (px as f32 - size.height() * scale) / 2.0,
    );
    let mut pixmap = resvg::tiny_skia::Pixmap::new(px, px).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty),
        &mut pixmap.as_mut(),
    );
    pixmap
}

/// The .ico as rc.exe's .res: an empty first entry, one RT_ICON per image (ids 1..n) and RT_GROUP_ICON 1 (the .ico's
/// directory with ids for offsets).
fn windows_icon() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return;
    }
    let ico_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/favicon.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());
    let ico = std::fs::read(&ico_path).unwrap_or_else(|e| panic!("{}: {e}", ico_path.display()));
    let u16_at = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]);
    assert!(
        ico.len() >= 6 && u16_at(0) == 0 && u16_at(2) == 1,
        "favicon.ico: not an icon file"
    );
    let count = u16_at(4) as usize;
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    let mut resources = Vec::new();
    resource(&mut resources, 0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(count as u16).to_le_bytes());
    for i in 0..count {
        let e = 6 + 16 * i;
        let (size, offset) = (u32_at(e + 8) as usize, u32_at(e + 12) as usize);
        let image = ico
            .get(offset..offset + size)
            .expect("favicon.ico: an image past the file's end");
        let id = (i + 1) as u16;
        // MOVEABLE | DISCARDABLE
        resource(&mut resources, RT_ICON, id, 0x1010, image);
        // GRPICONDIRENTRY: the ICONDIRENTRY's first 12 bytes, then the resource id instead of the offset
        group.extend_from_slice(&ico[e..e + 12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    // MOVEABLE | PURE | DISCARDABLE
    resource(&mut resources, RT_GROUP_ICON, 1, 0x1030, &group);
    // US English
    const RT_VERSION: u16 = 16;
    let version = version_info();
    resource_lang(&mut resources, RT_VERSION, 1, 0x0030, 0x0409, &version);
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("bsr-app-icon.res");
    std::fs::write(&dest, resources).unwrap();
    println!("cargo:rustc-link-arg-bins={}", dest.display());
}

/// VS_VERSIONINFO as rc.exe writes it; prerelease unless BSR_APP_RELEASE is "release".
fn version_info() -> Vec<u8> {
    println!("cargo:rerun-if-env-changed=BSR_APP_RELEASE");
    let pkg = env!("CARGO_PKG_VERSION");
    let release = std::env::var("BSR_APP_RELEASE").unwrap_or_else(|_| "dev".into());
    let label = format!("{pkg} {release}");
    let mut parts = pkg
        .split(['.', '-'])
        .map(|p| p.parse::<u16>().unwrap_or(0))
        .chain(std::iter::repeat(0));
    let v: [u16; 4] = [
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
        0,
    ];
    let version_high = ((v[0] as u32) << 16) | v[1] as u32;
    let version_low = ((v[2] as u32) << 16) | v[3] as u32;
    let mut fixed = Vec::new();
    // dwSignature, dwStrucVersion, the file and product versions, the flags' mask and flags (VS_FF_PRERELEASE),
    // VOS_NT_WINDOWS32, VFT_APP, no subtype, no date
    let prerelease = if release.eq_ignore_ascii_case("release") {
        0
    } else {
        2
    };
    for d in [
        0xFEEF04BDu32,
        0x0001_0000,
        version_high,
        version_low,
        version_high,
        version_low,
        0x3F,
        prerelease,
        0x0004_0004,
        1,
        0,
        0,
        0,
    ] {
        fixed.extend_from_slice(&d.to_le_bytes());
    }
    let file_version = format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3]);
    let strings = [
        ("CompanyName", "BeatLeader"),
        ("FileDescription", "Beat Saber Replayer"),
        ("FileVersion", file_version.as_str()),
        ("InternalName", "bsr-app"),
        ("OriginalFilename", "Beat Saber Replayer.exe"),
        ("ProductName", "Beat Saber Replayer"),
        ("ProductVersion", label.as_str()),
    ];
    let table: Vec<Vec<u8>> = strings
        .iter()
        .map(|(k, s)| {
            let value = utf16z(s);
            // wValueLength counts WCHARs including the terminator.
            version_node(k, 1, &value, (value.len() / 2) as u16, &[])
        })
        .collect();
    let string_table = version_node("040904B0", 1, &[], 0, &table);
    let string_info = version_node("StringFileInfo", 1, &[], 0, &[string_table]);
    let translation = version_node("Translation", 0, &[0x09, 0x04, 0xB0, 0x04], 4, &[]);
    let var_info = version_node("VarFileInfo", 1, &[], 0, &[translation]);
    version_node(
        "VS_VERSION_INFO",
        0,
        &fixed,
        fixed.len() as u16,
        &[string_info, var_info],
    )
}

fn utf16z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// wLength, wValueLength, wType, key, DWORD padding, value, DWORD-aligned children; wLength excludes trailing padding.
fn version_node(
    key: &str,
    kind: u16,
    value: &[u8],
    value_len: u16,
    children: &[Vec<u8>],
) -> Vec<u8> {
    let mut node = vec![0, 0];
    node.extend_from_slice(&value_len.to_le_bytes());
    node.extend_from_slice(&kind.to_le_bytes());
    node.extend_from_slice(&utf16z(key));
    while node.len() % 4 != 0 {
        node.push(0);
    }
    node.extend_from_slice(value);
    for child in children {
        while node.len() % 4 != 0 {
            node.push(0);
        }
        node.extend_from_slice(child);
    }
    let len = (node.len() as u16).to_le_bytes();
    node[0] = len[0];
    node[1] = len[1];
    node
}

/// Type and name as ordinals, language neutral.
fn resource(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    resource_lang(out, kind, name, flags, 0, data);
}

fn resource_lang(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, lang: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&[0xff, 0xff]);
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&[0xff, 0xff]);
    out.extend_from_slice(&name.to_le_bytes());
    // DataVersion, MemoryFlags, LanguageId, Version, Characteristics
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&lang.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}
