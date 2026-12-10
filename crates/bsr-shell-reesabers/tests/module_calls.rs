//! The module's calls for setups against the page's JS (tests/fixtures/js-reesabers.json `plans`): the plans' steps,
//! files that fail, the adapters' rules.

mod common;

use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::*;
use common::{fixture, num, records_of, section, setup_of};

fn status_failed(status: &str) -> bool {
    match json::parse(status) {
        Ok(s) => !s.truthy() || s.get("failed").is_some_and(Json::truthy),
        Err(_) => true,
    }
}

fn call(op: &Op) -> Json {
    let n = |v: u8| num(f64::from(v));
    Json::Arr(match op {
        Op::Stop => vec![Json::str("set_extension"), Json::Null],
        Op::Start => vec![Json::str("set_extension"), Json::str("module")],
        Op::Asset { file_id, file } => vec![
            Json::str("asset"),
            num(*file_id),
            file.get("name").cloned().unwrap_or(Json::Null),
        ],
        Op::Unequip {
            category,
            hand,
            index,
        } => vec![Json::str("unequip"), n(*category), n(*hand), n(*index)],
        Op::Equip {
            category,
            hand,
            index,
            file_id,
            settings,
        } => vec![
            Json::str("equip"),
            n(*category),
            n(*hand),
            n(*index),
            num(*file_id),
            Json::str(settings),
        ],
        Op::Settings {
            category,
            hand,
            index,
            settings,
        } => vec![
            Json::str("settings"),
            n(*category),
            n(*hand),
            n(*index),
            Json::str(settings),
        ],
        Op::DropAsset { file_id } => vec![Json::str("drop"), num(*file_id)],
        Op::Preferences { preferences } => vec![Json::str("preferences"), Json::str(preferences)],
    })
}

fn outcome_json(o: &Outcome) -> Json {
    let slots = o
        .slots
        .iter()
        .map(|s| {
            let mut v = vec![
                ("list".to_owned(), Json::str(s.list)),
                ("index".into(), num(f64::from(s.index))),
                ("presetId".into(), num(s.preset_id)),
                ("fileId".into(), num(s.file_id)),
            ];
            for (k, x) in [
                ("file", &s.file),
                ("preset", &s.preset),
                ("author", &s.author),
            ] {
                if let Some(x) = x {
                    v.push((k.to_owned(), x.clone()));
                }
            }
            v.push(("drawn".into(), Json::Bool(s.drawn)));
            Json::Obj(v)
        })
        .collect();
    Json::Obj(vec![
        ("slots".into(), Json::Arr(slots)),
        (
            "errors".into(),
            Json::Arr(o.errors.iter().map(|e| Json::str(e)).collect()),
        ),
    ])
}

fn carry_out(
    applied: &Applied,
    failed: bool,
    setup: &Setup,
    records: &[(f64, Result<Json, String>)],
    missing: &[f64],
    unreadable: &[(f64, String)],
) -> Plan {
    match plan(applied, failed, setup, records) {
        Planned::Done(p) => p,
        Planned::Fetch(pending) => {
            let downloads: Vec<Result<(), String>> = pending
                .files
                .iter()
                .map(|(id, f)| {
                    if missing.contains(id) {
                        Err(format!(
                            "{}: 404",
                            f.get("name")
                                .map_or_else(|| "undefined".to_owned(), Json::to_js_string)
                        ))
                    } else {
                        Ok(())
                    }
                })
                .collect();
            pending
                .finish(&downloads, |op| {
                    Ok(match op {
                        Op::Asset { file_id, .. } => unreadable
                            .iter()
                            .filter(|(k, _)| k == file_id)
                            .map(|(_, e)| e.clone())
                            .collect(),
                        _ => Vec::new(),
                    })
                })
                .unwrap()
        }
    }
}

#[test]
fn module_calls_as_the_page() {
    let fx = fixture();
    let p = fx.get("plans").unwrap();
    let records: Vec<(f64, Json)> = records_of(p.get("records").unwrap())
        .into_iter()
        .chain(records_of(p.get("fetched").unwrap()))
        .map(|(id, r)| (id, normalize_record(&r).unwrap()))
        .collect();
    let steps = section(p, &["steps"]);
    assert!(steps.len() >= 20);
    let mut applied = Applied::default();
    let mut ops_seen = [false; 7];
    let (mut downloads_failed, mut unreadable_seen) = (false, false);
    for (k, step) in steps.iter().enumerate() {
        let setup = setup_of(step.get("setup").unwrap());
        let failed = applied.module && status_failed(step.get("status").unwrap().as_str().unwrap());
        let wanted: Vec<(f64, Result<Json, String>)> = setup
            .preset_ids()
            .into_iter()
            .map(|id| {
                (
                    id,
                    records
                        .iter()
                        .find(|(r, _)| *r == id)
                        .map(|(_, r)| r.clone())
                        .ok_or_else(|| {
                            format!("preset {}: 404", bsr_shell_core::number::js_number(id))
                        }),
                )
            })
            .collect();
        let missing: Vec<f64> = step
            .get("missing")
            .and_then(Json::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        let unreadable: Vec<(f64, String)> = match step.get("unreadable") {
            Some(Json::Obj(kv)) => kv
                .iter()
                .map(|(id, e)| (id.parse().unwrap(), e.as_str().unwrap().to_owned()))
                .collect(),
            _ => Vec::new(),
        };
        downloads_failed |= !missing.is_empty();
        unreadable_seen |= !unreadable.is_empty();
        let plan = carry_out(&applied, failed, &setup, &wanted, &missing, &unreadable);
        let calls = Json::Arr(plan.ops.iter().map(call).collect());
        assert_eq!(&calls, step.get("calls").unwrap(), "step {k}: the calls");
        assert_eq!(
            plan.outcome.as_ref().map_or(Json::Null, outcome_json),
            *step.get("result").unwrap(),
            "step {k}: the result"
        );
        for op in &plan.ops {
            let i = match op {
                Op::Stop => 0,
                Op::Start => 1,
                Op::Asset { .. } => 2,
                Op::Unequip { .. } => 3,
                Op::Equip { .. } => 4,
                Op::Settings { .. } => 5,
                Op::DropAsset { .. } => 6,
                Op::Preferences { .. } => unreachable!("the page's setups had no preferences"),
            };
            ops_seen[i] = true;
        }
        applied = plan.applied;
    }
    assert_eq!(ops_seen, [true; 7], "the steps call everything");
    assert!(
        downloads_failed && unreadable_seen,
        "the steps fail downloads and files"
    );
}

#[test]
fn failed_files_leave_their_groups_out() {
    let rec = json::parse(r#"{"id":1,"name":"P","files":[{"id":10,"name":"a","rootType":0},{"id":11,"name":"b","rootType":2}]}"#).unwrap();
    let records = vec![(1.0, Ok(normalize_record(&rec).unwrap()))];
    let setup = setup_of(&json::parse(r#"{"equipped":{"leftSabers":[{"presetId":1,"fileId":10}],"platform":[{"presetId":1,"fileId":11}]}}"#).unwrap());
    let unreadable = vec![(11.0, "b: Corrupted zip archive".to_owned())];
    let first = carry_out(
        &Applied::default(),
        false,
        &setup,
        &records,
        &[],
        &unreadable,
    );
    assert_eq!(
        first.outcome.as_ref().unwrap().errors,
        ["b: Corrupted zip archive"]
    );
    assert_eq!(first.applied.unreadable, unreadable);
    assert_eq!(first.applied.slots.len(), 1);
    let again = carry_out(&first.applied, false, &setup, &records, &[], &[]);
    assert!(
        !again.ops.iter().any(|op| matches!(op, Op::Asset { .. })),
        "{:?}",
        again.ops
    );
    assert_eq!(again.outcome.unwrap().errors, ["b: Corrupted zip archive"]);
    let restarted = carry_out(&first.applied, true, &setup, &records, &[], &[]);
    assert!(
        restarted.ops.contains(&Op::Start)
            && restarted.applied.unreadable.is_empty()
            && restarted.applied.slots.len() == 2
    );
    let Planned::Fetch(pending) = plan(&Applied::default(), false, &setup, &records) else {
        panic!("a fresh module fetches")
    };
    let mut sent = 0;
    let r = pending.finish(&[Ok(()), Ok(())], |op| {
        sent += 1;
        if *op == Op::Start {
            Err("no module".into())
        } else {
            Ok(Vec::new())
        }
    });
    assert_eq!((r, sent), (Err("no module".to_owned()), 1));
}

#[test]
fn the_adapters_rules() {
    let doc = json::parse(r#"{"equipped":{"leftSabers":[{"presetId":1,"fileId":10},{"presetId":2,"fileId":20}],"rightSabers":[{"presetId":2,"fileId":20}],"bombs":[{"presetId":3,"fileId":30}]}}"#).unwrap();
    let setup = setup_of(&doc);
    let kept = setup.without_presets(&[2.0]);
    assert_eq!(
        (
            kept.list("leftSabers").len(),
            kept.list("rightSabers").len(),
            kept.list("bombs").len()
        ),
        (1, 0, 1)
    );
    let rec = |id: f64, root: f64| {
        json::parse(&format!(
            r#"{{"id":{id},"name":"P{id}","files":[{{"id":{},"name":"F","rootType":{root}}}]}}"#,
            id * 10.0
        ))
        .unwrap()
    };
    let records = vec![(1.0, Ok(rec(1.0, 0.0))), (3.0, Ok(rec(3.0, 12.0)))];
    let plan = carry_out(&Applied::default(), false, &kept, &records, &[], &[]);
    let outcome = plan.outcome.unwrap();
    assert_eq!(
        outcome.first_saber().map(|s| (s.list, s.preset_id)),
        Some(("leftSabers", 1.0))
    );
    let bombs_only =
        setup_of(&json::parse(r#"{"equipped":{"bombs":[{"presetId":3,"fileId":30}]}}"#).unwrap());
    assert!(plan_first_saber(&bombs_only, &records).is_none());
}

fn plan_first_saber(setup: &Setup, records: &[(f64, Result<Json, String>)]) -> Option<f64> {
    carry_out(&Applied::default(), false, setup, records, &[], &[])
        .outcome
        .and_then(|o| o.first_saber().map(|s| s.preset_id))
}
