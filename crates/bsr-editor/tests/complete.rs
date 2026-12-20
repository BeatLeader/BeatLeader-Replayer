use bsr_editor::model::*;
use bsr_editor::Project;

fn note(b: f64) -> Note {
    Note {
        b,
        x: 1,
        y: 0,
        c: 0,
        d: 1,
        a: 0,
        fake: false,
        custom_data: None,
    }
}

/// A saved map of two difficulties with a song file.
fn map() -> Vec<(String, Vec<u8>)> {
    let mut p = Project::new_map("song.egg", b"not a song".to_vec(), 120.0);
    p.add_difficulty("Standard", "Hard", false).unwrap();
    for (i, slot) in p.slots.iter_mut().enumerate() {
        let id = slot.doc.next_id();
        slot.doc.notes.push(id, note(4.0 + i as f64));
    }
    p.export().0
}

fn only(files: &[(String, Vec<u8>)], names: &[&str]) -> Vec<(String, Vec<u8>)> {
    files
        .iter()
        .filter(|(n, _)| names.contains(&n.as_str()))
        .cloned()
        .collect()
}

#[test]
fn the_rest_of_a_partly_opened_map_comes_in() {
    let files = map();
    let whole = Project::from_files(files.clone()).unwrap();
    let order: Vec<String> = whole.slots.iter().map(|s| s.difficulty.clone()).collect();
    assert_eq!(order.len(), 2);
    // the mirror's part: Info.dat and the played difficulty, the last in the Info's order
    let played = whole.filename(1);
    let mut p = Project::from_files(only(&files, &["Info.dat", &played])).unwrap();
    assert_eq!(p.slots.len(), 1);
    assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
    assert!(p.file("song.egg").is_none());
    // an edit before the rest arrives
    let doc = &mut p.slot().doc;
    let id = doc.next_id();
    doc.notes.push(id, note(9.0));

    assert!(p.add_files(files.clone()));
    let now: Vec<String> = p.slots.iter().map(|s| s.difficulty.clone()).collect();
    assert_eq!(now, order);
    assert_eq!(p.current, 1);
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    assert_eq!(p.file("song.egg"), Some(&b"not a song"[..]));
    assert_eq!(p.slots[1].doc.notes.iter().count(), 2);
    assert_eq!(p.slots[0].doc.notes.iter().count(), 1);

    // nothing more to add; the saved map holds every file once
    assert!(!p.add_files(files.clone()));
    let (saved, _) = p.export();
    let mut names: Vec<&str> = saved.iter().map(|(n, _)| n.as_str()).collect();
    names.sort();
    let mut want: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    want.sort();
    assert_eq!(names, want);
}

#[test]
fn a_zip_in_a_folder_completes_the_map() {
    let files = map();
    let whole = Project::from_files(files.clone()).unwrap();
    let played = whole.filename(0);
    let mut p = Project::from_files(only(&files, &["Info.dat", &played])).unwrap();
    let named: Vec<(String, &[u8])> = files
        .iter()
        .map(|(n, b)| (format!("Some map/{n}"), b.as_slice()))
        .collect();
    let zip = bsr_format::zip::stored_zip(named.iter().map(|(n, b)| (n.as_str(), *b)));
    assert!(p.add_zip(&zip).unwrap());
    assert_eq!(p.slots.len(), 2);
    assert_eq!(p.current, 0);
    assert!(p.file("song.egg").is_some());
}

#[test]
fn a_missing_difficulty_comes_from_the_mirror() {
    let files = map();
    let whole = Project::from_files(files.clone()).unwrap();
    let (other, played) = (whole.filename(0), whole.filename(1));
    let (characteristic, difficulty) = (
        whole.slots[0].characteristic.clone(),
        whole.slots[0].difficulty.clone(),
    );
    let mut p = Project::from_files(only(&files, &["Info.dat", &played])).unwrap();
    let wanted = p.mirror_files(&characteristic, &difficulty);
    assert_eq!(
        wanted,
        [(other.clone(), format!("{characteristic}/{difficulty}.dat"))]
    );
    let played_slot = (&whole.slots[1].characteristic, &whole.slots[1].difficulty);
    assert!(p.mirror_files(played_slot.0, played_slot.1).is_empty());

    assert!(p.add_files(only(&files, &[&other])));
    assert_eq!(p.slots.len(), 2);
    assert!(p.mirror_files(&characteristic, &difficulty).is_empty());
    assert!(p.select(&characteristic, &difficulty));
}
