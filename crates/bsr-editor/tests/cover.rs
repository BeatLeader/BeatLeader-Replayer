use bsr_editor::{Format, Project};
use bsr_format::Info;

const JPG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

fn new_map() -> Project {
    Project::new_map("song.egg", b"not a song".to_vec(), 120.0)
}

fn names(files: &[(String, Vec<u8>)]) -> Vec<&str> {
    let mut out: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    out.sort();
    out
}

fn info(files: &[(String, Vec<u8>)]) -> Info {
    let (_, bytes) = files.iter().find(|(n, _)| n == "Info.dat").unwrap();
    Info::parse(bytes).unwrap()
}

fn export(p: &mut Project, format: Format) -> Vec<(String, Vec<u8>)> {
    p.format = format;
    p.export().0
}

#[test]
fn a_new_map_names_no_cover() {
    for format in [Format::Legacy, Format::V4] {
        let files = export(&mut new_map(), format);
        let text = String::from_utf8(files[0].1.clone()).unwrap();
        let key = match format {
            Format::Legacy => "\"_coverImageFilename\":\"\"",
            Format::V4 => "\"coverImageFilename\":\"\"",
        };
        assert!(text.contains(key), "{format:?}: {text}");
        assert!(!names(&files)
            .iter()
            .any(|n| n.ends_with(".jpg") || n.ends_with(".png")));
        let again = Project::from_files(files).unwrap();
        assert_eq!(again.info.cover_image_filename, "");
    }
}

#[test]
fn a_picked_cover_saves_and_reopens() {
    for format in [Format::Legacy, Format::V4] {
        let mut p = new_map();
        assert_eq!(p.set_cover(JPG.to_vec()).unwrap(), "cover.jpg");
        let files = export(&mut p, format);
        assert_eq!(info(&files).cover_image_filename, "cover.jpg");
        let mut again = Project::from_files(files).unwrap();
        assert_eq!(again.info.cover_image_filename, "cover.jpg");
        assert_eq!(again.file("cover.jpg"), Some(JPG));
        let files = export(&mut again, format);
        assert_eq!(files.iter().find(|(n, _)| n == "cover.jpg").unwrap().1, JPG);
    }
}

#[test]
fn another_cover_replaces_the_old_one() {
    let mut p = new_map();
    p.set_cover(JPG.to_vec()).unwrap();
    assert_eq!(p.set_cover(PNG.to_vec()).unwrap(), "cover.png");
    let files = p.export().0;
    assert_eq!(info(&files).cover_image_filename, "cover.png");
    assert_eq!(
        names(&files),
        [
            "ExpertPlusStandard.dat",
            "Info.dat",
            "cover.png",
            "song.egg"
        ]
    );

    p.set_cover(JPG.to_vec()).unwrap();
    assert_eq!(p.file("cover.jpg"), Some(JPG));
    assert!(p.file("cover.png").is_none());

    p.remove_cover();
    let files = p.export().0;
    assert_eq!(info(&files).cover_image_filename, "");
    assert_eq!(
        names(&files),
        ["ExpertPlusStandard.dat", "Info.dat", "song.egg"]
    );
}

#[test]
fn only_jpg_and_png_are_covers() {
    let mut p = new_map();
    p.set_cover(PNG.to_vec()).unwrap();
    assert!(p.set_cover(b"GIF89a".to_vec()).is_err());
    assert_eq!(p.info.cover_image_filename, "cover.png");
    assert_eq!(p.file("cover.png"), Some(PNG));
}

#[test]
fn an_opened_map_keeps_a_cover_named_elsewhere_too() {
    let mut p = new_map();
    p.set_cover(JPG.to_vec()).unwrap();
    p.info.custom_data = serde_json::value::RawValue::from_string(
        r#"{"_contributors":[{"_role":"Mapper","_name":"A","_iconPath":"cover.jpg"}]}"#.into(),
    )
    .ok();
    let mut opened = Project::from_files(p.export().0).unwrap();
    opened.set_cover(PNG.to_vec()).unwrap();
    let files = opened.export().0;
    assert_eq!(
        names(&files),
        [
            "ExpertPlusStandard.dat",
            "Info.dat",
            "cover.jpg",
            "cover.png",
            "song.egg"
        ]
    );
}

#[test]
fn a_cover_replaced_before_the_rest_of_the_map_came_in_stays_out() {
    let mut whole = new_map();
    whole.set_cover(JPG.to_vec()).unwrap();
    let files = whole.export().0;
    let part: Vec<(String, Vec<u8>)> = files
        .iter()
        .filter(|(n, _)| n.ends_with(".dat"))
        .cloned()
        .collect();
    let mut p = Project::from_files(part).unwrap();
    p.set_cover(PNG.to_vec()).unwrap();
    p.add_files(files);
    let saved = p.export().0;
    assert_eq!(info(&saved).cover_image_filename, "cover.png");
    assert_eq!(
        names(&saved),
        [
            "ExpertPlusStandard.dat",
            "Info.dat",
            "cover.png",
            "song.egg"
        ]
    );
}
