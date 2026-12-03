//! A map preview's cut point is on the drawn note: a Noodle note moved by its path animation is cut where it is drawn,
//! the point the debris' cut record uses too. Synthetic v2 map, no files needed.

use bsr_format::package::MapFiles;
use bsr_format::zip::ZipEntry;
use bsr_format::LoadedMap;
use bsr_game::debris::NoteDebrisSpawner;
use bsr_game::{Level, Options};

fn entry(name: &str, data: &str) -> ZipEntry {
    ZipEntry { name: name.into(), data: data.as_bytes().to_vec(), crc_ok: true }
}

/// Standard Hard (120 BPM, NJS 10, Noodle Extensions required): plain notes and notes whose path animation offsets
/// them by two lanes (+1.2 m in x) and one layer.
fn map() -> LoadedMap {
    let info = r#"{"_version":"2.0.0","_songName":"pv","_songSubName":"","_songAuthorName":"","_levelAuthorName":"","_beatsPerMinute":120,
        "_songTimeOffset":0,"_shuffle":0,"_shufflePeriod":0.5,"_previewStartTime":0,"_previewDuration":10,"_songFilename":"song.egg",
        "_coverImageFilename":"cover.jpg","_environmentName":"DefaultEnvironment","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
        "_difficultyBeatmaps":[{"_difficulty":"Hard","_difficultyRank":5,"_beatmapFilename":"Hard.dat","_noteJumpMovementSpeed":10,
        "_noteJumpStartBeatOffset":0,"_customData":{"_requirements":["Noodle Extensions"]}}]}]}"#;
    let beatmap = r#"{"_version":"2.0.0","_events":[],"_obstacles":[],
      "_notes":[{"_time":8,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1},
                {"_time":10,"_lineIndex":1,"_lineLayer":0,"_type":0,"_cutDirection":1,
                 "_customData":{"_animation":{"_position":[[2,1,0,0],[2,1,0,1]]}}},
                {"_time":12,"_lineIndex":2,"_lineLayer":0,"_type":1,"_cutDirection":1},
                {"_time":14,"_lineIndex":2,"_lineLayer":1,"_type":1,"_cutDirection":0,
                 "_customData":{"_animation":{"_position":[[-2,0,0,0],[-2,0,0,1]]}}}]}"#;
    let files = MapFiles::from_entries(vec![entry("Info.dat", info), entry("Hard.dat", beatmap)]);
    files.load("Standard", "Hard").expect("map").expect("complete")
}

#[test]
fn preview_cuts_are_on_the_drawn_note() {
    let m = map();
    let mut replay = bsr_game::preview::replay(&m, "Standard");
    let mut level = Level::new(&m, &replay, &Options { preview: true, ..Options::default() });
    assert!(level.mods.noodle && level.heck.is_some(), "Noodle Extensions active");
    replay.notes = bsr_game::preview::cut_events(&level, false);
    level.rematch(&replay);
    let debris = NoteDebrisSpawner::new(&level, &replay.notes, None);
    let mut checked = 0;
    let mut moved = 0;
    for rec in debris.cuts() {
        let ev = &level.replay.events[rec.event as usize];
        let cut = replay.notes[ev.index as usize].cut.as_ref().expect("a cut");
        let p = glam::Vec3::new(cut.cut_point.x, cut.cut_point.y, cut.cut_point.z);
        // the stand-in's cut point = the debris' (the drawn note's centre)
        assert!((p - rec.cut_point).length() < 1e-5, "note {} at {}: cut point {p} vs the drawn note's {}", rec.note, level.notes[rec.note as usize].time, rec.cut_point);
        // the animated notes are cut away from their lane: two lanes over
        let n = &level.notes[rec.note as usize];
        let lane_x = (n.line_index as f32 - 1.5) * 0.6;
        if (p.x - lane_x).abs() > 1.0 {
            moved += 1;
        }
        checked += 1;
    }
    assert_eq!(checked, 4);
    assert_eq!(moved, 2, "the two animated notes cut where they are drawn");
}
