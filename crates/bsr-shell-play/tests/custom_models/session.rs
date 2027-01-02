use bsr_shell_core::json::Json;
use bsr_shell_play::custom_models::{
    Adds, Choice, Command, FileInfo, Host, ModelError, ModelKind, ModelRef, ModelState, Models,
    Part, Progress, Selection,
};

use super::{lib, loads, on, report, s, settings, A, B, C};

struct Run {
    models: Models,
    log: Vec<Command>,
}

impl Run {
    fn new(selection: Selection) -> Run {
        let mut models = Models::new();
        models.select(selection);
        let log = models.take_commands();
        Run { models, log }
    }

    fn take(&mut self) -> Vec<Command> {
        let out = self.models.take_commands();
        self.log.extend(out.clone());
        out
    }

    fn file(&self, source: &ModelRef) -> u32 {
        loads(&self.log)
            .into_iter()
            .rev()
            .find(|(_, s)| s == source)
            .unwrap()
            .0
    }

    fn land(&mut self, source: &ModelRef, report_text: &str) -> usize {
        let file = self.file(source);
        self.models.progress(
            file,
            Progress::Converting,
            FileInfo {
                name: "file".into(),
                ..Default::default()
            },
        );
        self.models.converted(file);
        let begin = self
            .take()
            .into_iter()
            .find_map(|c| match c {
                Command::Begin { slot, file: f, .. } if f == file => Some(slot),
                _ => None,
            })
            .expect("begin");
        assert_eq!(self.models.installing(), vec![begin]);
        self.models.installed(begin, report(report_text));
        begin
    }
}

const SABER: &str = r#"{"model":{"name":"Neon","author":"A"},"trails":[1,1],"supplies":15,"stats":{"programs_failed":0}}"#;
const OTHER: &str = r#"{"model":{"name":"Blade","author":"B"},"trails":[0,2],"supplies":15,"stats":{"programs_failed":1}}"#;

#[test]
fn a_file_for_both_hands_draws_in_one_slot() {
    let mut run = Run::new(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s(A)),
    ]));
    assert_eq!(loads(&run.log).len(), 1);
    let view = run.models.part(Part::SaberLeft);
    assert_eq!(
        (view.state, view.line.as_str()),
        (ModelState::Loading, "Loading a kept saber…")
    );
    let slot = run.land(&lib(A), SABER);
    assert_eq!(slot, 0);
    assert_eq!(run.take(), vec![Command::Parts { slot: 0, mask: 15 }]);
    assert!(run.models.settled());
    let view = run.models.part(Part::TrailRight);
    assert_eq!(
        (view.state, view.line.as_str(), view.name.as_str()),
        (ModelState::Active, "Neon by A", "Neon")
    );
    assert_eq!(run.models.uploads(), vec!["leftSabers", "rightSabers"]);
}

#[test]
fn a_replacement_draws_once_ready_and_a_failed_one_keeps_the_old() {
    let mut run = Run::new(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s(A)),
    ]));
    run.land(&lib(A), SABER);
    run.take();
    run.models.select(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s(B)),
    ]));
    let commands = run.take();
    assert_eq!(loads(&commands).len(), 1);
    assert!(
        !commands.iter().any(|c| matches!(c, Command::Parts { .. })),
        "{commands:?}"
    );
    assert_eq!(run.models.part(Part::SaberRight).state, ModelState::Loading);
    assert_eq!(run.models.masks()[0], 15);
    let slot = run.land(&lib(B), OTHER);
    assert_eq!(slot, 1);
    let mut moved = run.take();
    moved.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(
        moved,
        vec![
            Command::Parts {
                slot: 0,
                mask: Part::SaberLeft.bit() | Part::TrailLeft.bit()
            },
            Command::Parts {
                slot: 1,
                mask: Part::SaberRight.bit() | Part::TrailRight.bit()
            }
        ]
    );
    assert_eq!(
        run.models.part(Part::SaberRight).line,
        "Blade by B (some effects could not be translated)"
    );
    let c = lib(C);
    run.models.select(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s(C)),
    ]));
    run.take();
    let file = run.file(&c);
    run.models
        .progress(file, Progress::Converting, FileInfo::default());
    run.models.failed(file, "not a SaberFactory bundle");
    assert!(run.take().is_empty());
    let view = run.models.part(Part::SaberRight);
    assert_eq!(
        (view.state, view.error, view.line.as_str()),
        (ModelState::Active, true, "not a SaberFactory bundle")
    );
    assert_eq!(
        run.models.masks()[1],
        Part::SaberRight.bit() | Part::TrailRight.bit()
    );
    assert_eq!(
        run.models.error_of(ModelKind::Saber, &c),
        Some("not a SaberFactory bundle")
    );
    run.models.retry();
    assert_eq!(loads(&run.take()).len(), 1);
}

#[test]
fn a_file_that_failed_to_install_is_forgotten_once_unwanted() {
    let mut run = Run::new(settings(&[on(ModelKind::Wall), ("customWall", s(A))]));
    let file = run.file(&lib(A));
    run.models.converted(file);
    let slot = run
        .take()
        .into_iter()
        .find_map(|c| match c {
            Command::Begin { slot, .. } => Some(slot),
            _ => None,
        })
        .expect("begin");
    run.models.install_failed(slot, "broken");
    assert_eq!(run.take(), vec![Command::Clear { slot }]);
    run.models
        .select(settings(&[on(ModelKind::Wall), ("customWall", s(B))]));
    assert!(run.take().contains(&Command::Forget { file }));
}

#[test]
fn a_trail_without_trails_and_trails_from_another_file() {
    let mut run = Run::new(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(B)),
        ("customTrailRight", s(A)),
    ]));
    assert_eq!(loads(&run.log).len(), 2);
    run.land(&lib(B), OTHER);
    run.land(&lib(A), SABER);
    let masks = run.models.masks();
    assert_eq!(
        masks[0] | masks[1],
        Part::SaberLeft.bit() | Part::TrailLeft.bit() | Part::TrailRight.bit()
    );
    assert_eq!(
        run.models.part(Part::TrailLeft).line,
        "Blade has no trail for this hand: none draws."
    );
    assert_eq!(run.models.part(Part::SaberRight).state, ModelState::Default);
    assert_eq!(run.models.uploads(), vec!["leftSabers"]);
}

#[test]
fn switching_off_parks_and_switching_on_skips_the_conversion() {
    let sel = settings(&[on(ModelKind::Wall), ("customWall", s(A))]);
    let mut run = Run::new(sel.clone());
    run.land(&lib(A), r#"{"model":{"name":"Box"},"supplies":128}"#);
    run.take();
    run.models.select(settings(&[("customWall", s(A))]));
    assert_eq!(run.take(), vec![Command::Clear { slot: 0 }]);
    assert!(run.models.settled());
    assert_eq!(run.models.part(Part::Wall).state, ModelState::Default);
    run.models.select(sel);
    let again = run.take();
    assert!(loads(&again).is_empty());
    assert!(
        matches!(again[0], Command::Begin { slot: 0, .. }),
        "{again:?}"
    );
    let mut run = Run::new(settings(&[on(ModelKind::Wall), ("customWall", s(A))]));
    for (k, md5) in [A, B, C, "11111111111111111111111111111111"]
        .into_iter()
        .enumerate()
    {
        if k > 0 {
            run.models
                .select(settings(&[on(ModelKind::Wall), ("customWall", s(md5))]));
            run.take();
        }
        run.land(&lib(md5), r#"{"model":{"name":"Box"}}"#);
        run.take();
    }
    let forgot: Vec<u32> = run
        .log
        .iter()
        .filter_map(|c| match c {
            Command::Forget { file } => Some(*file),
            _ => None,
        })
        .collect();
    assert_eq!(forgot, vec![run.file(&lib(A))]);
}

#[test]
fn notes_with_bombs_from_another_file() {
    let mut run = Run::new(settings(&[
        on(ModelKind::Note),
        ("customNote", s(A)),
        ("customBomb", s(B)),
        ("customDebris", s("game")),
    ]));
    let noted = r#"{"model":{"name":"Cubes","bomb":null}}"#;
    let bombed = r#"{"model":{"name":"Boom","bomb":{"mesh":1}}}"#;
    run.land(&lib(A), noted);
    run.land(&lib(B), bombed);
    let masks = run.models.masks();
    assert_eq!(masks[0], Part::Notes.bit());
    assert_eq!(masks[1], Part::Bombs.bit());
    assert_eq!(
        run.models.uploads(),
        vec!["leftNotes", "rightNotes", "bombs"]
    );
    assert_eq!(run.models.part(Part::Debris).state, ModelState::Default);
    let mut run = Run::new(settings(&[on(ModelKind::Note), ("customNote", s(A))]));
    run.land(&lib(A), noted);
    assert_eq!(
        run.models.masks()[0],
        Part::Notes.bit() | Part::Bombs.bit() | Part::Debris.bit()
    );
    assert_eq!(run.models.uploads(), vec!["leftNotes", "rightNotes"]);
    assert_eq!(
        run.models.part(Part::Bombs).line,
        "Cubes has no bombs: the game's draw."
    );
}

#[test]
fn a_full_set_of_slots_gives_an_old_one_up() {
    let names: Vec<String> = (0..9).map(|k| format!("{k:032x}")).collect();
    let keys = [
        "customSaberLeft",
        "customSaberRight",
        "customTrailLeft",
        "customTrailRight",
        "customNote",
        "customBomb",
        "customDebris",
        "customWall",
    ];
    let full = |swap: Option<&str>| {
        let mut pairs: Vec<(&str, Json)> = ModelKind::ALL.iter().map(|k| on(*k)).collect();
        for (k, key) in keys.iter().enumerate() {
            let value = if k == 0 {
                swap.unwrap_or(&names[0])
            } else {
                &names[k]
            };
            pairs.push((key, s(value)));
        }
        settings(&pairs)
    };
    let mut run = Run::new(full(None));
    assert_eq!(loads(&run.log).len(), 8);
    for name in &names[..8] {
        run.land(&lib(name), r#"{"model":{"name":"M"}}"#);
    }
    assert!(run.models.masks().iter().all(|m| *m != 0));
    run.models.select(full(Some(&names[8])));
    run.take();
    let file = run.file(&lib(&names[8]));
    run.models.converted(file);
    let commands = run.take();
    assert_eq!(commands[0], Command::Clear { slot: 0 });
    assert!(matches!(commands[1], Command::Begin { slot: 0, .. }));
}

#[test]
fn snapshots_and_failures_without_a_previous_model() {
    let mut run = Run::new(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s("ftp://x/a.saber")),
    ]));
    let file = run.file(&ModelRef::Url("ftp://x/a.saber".into()));
    run.models.failed(
        file,
        &ModelError::Scheme.text(ModelKind::Saber, Host::Browser),
    );
    let view = run.models.part(Part::SaberLeft);
    assert_eq!(
        (view.state, view.name.as_str()),
        (ModelState::Error, "a.saber")
    );
    let snapshot = run.models.snapshot(ModelKind::Saber);
    assert_eq!(
        snapshot.stringify(),
        r#"{"status":"error","name":"a.saber","author":null,"error":"Saber URL must use HTTP, HTTPS or blob.","parts":{"saberLeft":{"status":"error","choice":"ftp://x/a.saber","name":"a.saber","author":null,"error":"Saber URL must use HTTP, HTTPS or blob."},"saberRight":{"status":"default","choice":"","name":null,"author":null,"error":null},"trailLeft":{"status":"error","choice":"","name":"a.saber","author":null,"error":"Saber URL must use HTTP, HTTPS or blob."},"trailRight":{"status":"default","choice":"","name":null,"author":null,"error":null}}}"#
    );
    assert_eq!(
        Models::new().snapshot(ModelKind::Wall).stringify(),
        r#"{"status":"default","name":null,"author":null,"error":null,"parts":{"wall":{"status":"default","choice":"","name":null,"author":null,"error":null}}}"#
    );
}

#[test]
fn quick_adds_keep_every_file_and_use_the_last_started() {
    let line = |adds: &Adds, kind| adds.line(kind).cloned();
    let adding = |name: &str| Some((format!("Adding {name}"), false));
    let mut adds = Adds::default();
    let a = adds.start(ModelKind::Saber, "Adding A".into());
    let b = adds.start(ModelKind::Saber, "Adding B".into());
    assert_eq!(line(&adds, ModelKind::Saber), adding("B"));
    assert!(adds.kept(ModelKind::Saber, b, true, Host::Native));
    assert_eq!(line(&adds, ModelKind::Saber), None);
    assert!(!adds.kept(ModelKind::Saber, a, true, Host::Native));
    assert_eq!(line(&adds, ModelKind::Saber), None);

    let a = adds.start(ModelKind::Saber, "Adding A".into());
    let b = adds.start(ModelKind::Saber, "Adding B".into());
    assert!(adds.kept(ModelKind::Saber, a, true, Host::Native));
    assert_eq!(line(&adds, ModelKind::Saber), adding("B"));
    assert!(adds.kept(ModelKind::Saber, b, false, Host::Browser));
    assert_eq!(
        line(&adds, ModelKind::Saber),
        Some((
            ModelError::NotKept.text(ModelKind::Saber, Host::Browser),
            false
        ))
    );

    let a = adds.start(ModelKind::Note, "Adding A".into());
    adds.start(ModelKind::Note, "Adding B".into());
    adds.failed(ModelKind::Note, "B failed".into());
    assert_eq!(
        line(&adds, ModelKind::Note),
        Some(("B failed".into(), true))
    );
    assert!(adds.kept(ModelKind::Note, a, true, Host::Native));
    assert_eq!(
        line(&adds, ModelKind::Note),
        Some(("B failed".into(), true))
    );

    adds.start(ModelKind::Wall, "Adding A".into());
    let b = adds.start(ModelKind::Wall, "Adding B".into());
    adds.failed(ModelKind::Wall, "A failed".into());
    assert_eq!(
        line(&adds, ModelKind::Wall),
        Some(("A failed".into(), true))
    );
    assert!(adds.kept(ModelKind::Wall, b, true, Host::Native));
    assert_eq!(line(&adds, ModelKind::Wall), None);
}

fn player_saber(own: bool, apply: bool, shared: bool) -> (Selection, bool) {
    let values = [
        ("customSaberEnabled", Json::Bool(own)),
        ("customSaberLeft", s(A)),
        ("customTrailLeft", s("slim")),
        ("applyPlayerSettings", Json::Bool(apply)),
        ("playerSaber", Json::Bool(shared)),
    ];
    let get = |key: &str| {
        let value = values.iter().find(|(k, _)| *k == key)?;
        Some(value.1.clone())
    };
    Selection::read_recorded(&get, Some("https://ta.test/api/sabers/1"))
}

#[test]
fn the_players_saber_draws_in_both_hands_unless_the_viewer_chose_one() {
    let (selection, used) = player_saber(false, true, true);
    assert!(used);
    let url = ModelRef::Url("https://ta.test/api/sabers/1".into());
    let wanted = selection.wanted();
    for part in Part::of(ModelKind::Saber) {
        assert_eq!(wanted[*part as usize].as_ref().unwrap().source, url);
    }

    for (own, apply, shared) in [
        (true, true, true),
        (false, false, true),
        (false, true, false),
    ] {
        let (selection, used) = player_saber(own, apply, shared);
        assert!(!used);
        assert_eq!(selection.enabled(ModelKind::Saber), own);
    }
}

#[test]
fn a_recorded_saber_can_be_sealed() {
    let on =
        |key: &str| matches!(key, "applyPlayerSettings" | "playerSaber").then(|| Json::Bool(true));
    let (selection, used) = Selection::read_recorded(&on, Some("sealed:https://bk.test/sabers/1"));
    assert!(used);
    assert_eq!(
        *selection.choice(Part::SaberLeft),
        Choice::Model(ModelRef::Sealed("https://bk.test/sabers/1".into()))
    );
}

#[test]
fn a_saber_url_that_fails_draws_the_games_sabers() {
    for url in ["https://bk.test/saber", "sealed:https://bk.test/saber"] {
        failing_saber_url(url);
    }
}

fn failing_saber_url(url: &str) {
    let mut run = Run::new(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s(A)),
    ]));
    run.land(&lib(A), SABER);
    run.take();
    run.models.select(settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(url)),
        ("customSaberRight", s(url)),
    ]));
    run.take();
    assert_eq!(run.models.masks()[0], 15);
    let file = run.file(&ModelRef::parse(url));
    run.models.failed(file, "Saber download: HTTP 404");
    assert_eq!(run.models.masks()[0], 0);
    assert_eq!(run.models.part(Part::SaberLeft).state, ModelState::Error);
}
