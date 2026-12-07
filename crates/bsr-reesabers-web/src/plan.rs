//! site/src/app/ext.ts loadSetup's plans: what a player's extension module was given and the calls each setup takes
//! (bsr-shell-reesabers' plan and Pending::finish). The page fetches the records, the files and the module, and makes the
//! calls.

use bsr_shell_core::json::{self, Json};
use bsr_shell_reesabers::{self as reesabers, Applied, Op, Outcome, Pending, Planned};
use wasm_bindgen::prelude::*;

use crate::{object, parse, setup};

#[wasm_bindgen]
extern "C" {
    /// The page's call of one of a plan's ops (JSON); its answer: the Error log lines of the module's answer (a JSON
    /// array).
    #[wasm_bindgen(typescript_type = "(op: string) => string")]
    pub type OpCall;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn call(this: &OpCall, context: &JsValue, op: &str) -> Result<String, JsValue>;
}

fn op_json(op: &Op) -> Json {
    let n = |value: u8| Json::Num(f64::from(value));
    let slot = |name: &str, category: u8, hand: u8, index: u8| {
        object([
            ("op", Json::str(name)),
            ("category", n(category)),
            ("hand", n(hand)),
            ("index", n(index)),
        ])
    };
    Json::Obj(match op {
        Op::Stop => object([("op", Json::str("stop"))]),
        Op::Start => object([("op", Json::str("start"))]),
        Op::Asset { file_id, file } => object([
            ("op", Json::str("asset")),
            ("fileId", Json::Num(*file_id)),
            ("file", file.clone()),
            ("name", Json::str(&reesabers::asset_name(file))),
        ]),
        Op::Unequip {
            category,
            hand,
            index,
        } => slot("unequip", *category, *hand, *index),
        Op::Equip {
            category,
            hand,
            index,
            file_id,
            settings,
        } => {
            let mut out = slot("equip", *category, *hand, *index);
            out.push(("fileId".to_owned(), Json::Num(*file_id)));
            out.push(("settings".to_owned(), Json::str(settings)));
            out
        }
        Op::Settings {
            category,
            hand,
            index,
            settings,
        } => {
            let mut out = slot("settings", *category, *hand, *index);
            out.push(("settings".to_owned(), Json::str(settings)));
            out
        }
        Op::DropAsset { file_id } => {
            object([("op", Json::str("drop")), ("fileId", Json::Num(*file_id))])
        }
    })
}

/// loadSetup's slots and errors; a slot's file, preset and author only when the records have them.
fn outcome_json(outcome: &Outcome) -> Json {
    let slots = outcome.slots.iter().map(|slot| {
        let mut out = object([
            ("list", Json::str(slot.list)),
            ("index", Json::Num(f64::from(slot.index))),
            ("presetId", Json::Num(slot.preset_id)),
            ("fileId", Json::Num(slot.file_id)),
        ]);
        for (key, value) in [
            ("file", &slot.file),
            ("preset", &slot.preset),
            ("author", &slot.author),
        ] {
            if let Some(value) = value {
                out.push((key.to_owned(), value.clone()));
            }
        }
        out.push(("drawn".to_owned(), Json::Bool(slot.drawn)));
        Json::Obj(out)
    });
    let errors = outcome.errors.iter().map(|error| Json::str(error));
    Json::Obj(object([
        ("slots", Json::Arr(slots.collect())),
        ("errors", Json::Arr(errors.collect())),
    ]))
}

fn answer_json(outcome: Option<&Outcome>) -> Json {
    outcome.map_or(Json::Null, outcome_json)
}

/// What a player's extension module was given, and the plan waiting for its files.
#[wasm_bindgen]
#[derive(Default)]
pub struct ExtPlan {
    applied: Applied,
    pending: Option<Pending>,
}

#[wasm_bindgen]
impl ExtPlan {
    #[wasm_bindgen(constructor)]
    pub fn new() -> ExtPlan {
        ExtPlan::default()
    }

    /// The module was started and not stopped since.
    #[wasm_bindgen(getter)]
    pub fn running(&self) -> bool {
        self.applied.module
    }

    /// The calls `setup` (a setup document) takes. `status`: the player's extension_status() before the records were
    /// fetched; `records`: [{presetId, record} or {presetId, error}] for the setup's presets. JSON {done: {ops, outcome}}
    /// (the ops to make now; outcome null when the setup has no group) or {fetch: {fresh, files}} (the files to fetch,
    /// the module to load when fresh, then [`ExtPlan::finish`]).
    pub fn plan(&mut self, status: &str, setup_document: &str, records: &str) -> String {
        let records: Vec<(f64, Result<Json, String>)> = parse(records)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(|entry| {
                let id = entry
                    .get("presetId")
                    .and_then(Json::as_f64)
                    .unwrap_or(f64::NAN);
                let record = match entry.get("record") {
                    Some(record) => Ok(record.clone()),
                    None => Err(entry
                        .get("error")
                        .map(Json::to_js_string)
                        .unwrap_or_default()),
                };
                (id, record)
            })
            .collect();
        let failed = self.applied.module && reesabers::module_failed(status);
        self.pending = None;
        let answer = match reesabers::plan(&self.applied, failed, &setup(setup_document), &records)
        {
            Planned::Done(plan) => {
                let ops = plan.ops.iter().map(op_json).collect();
                let done = object([
                    ("ops", Json::Arr(ops)),
                    ("outcome", answer_json(plan.outcome.as_ref())),
                ]);
                self.applied = plan.applied;
                object([("done", Json::Obj(done))])
            }
            Planned::Fetch(pending) => {
                let files = pending.files.iter().map(|(_, file)| file.clone()).collect();
                let fetch = object([
                    ("fresh", Json::Bool(pending.fresh)),
                    ("files", Json::Arr(files)),
                ]);
                self.pending = Some(pending);
                object([("fetch", Json::Obj(fetch))])
            }
        };
        Json::Obj(answer).stringify()
    }

    /// The waiting plan's calls once its files are in: `downloads` [null, or a file's error] in the files' order; `call`
    /// makes each op. Its outcome (JSON, as in [`ExtPlan::plan`]); throws what an op's call threw (the module is then
    /// started over by the next plan).
    pub fn finish(&mut self, downloads: &str, call: &OpCall) -> Result<String, JsValue> {
        let Some(pending) = self.pending.take() else {
            return Err(JsValue::from_str("no plan waits for its files"));
        };
        let downloads: Vec<Result<(), String>> = parse(downloads)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(|download| match download {
                Json::Null => Ok(()),
                error => Err(error.to_js_string()),
            })
            .collect();
        let mut thrown = None;
        let finished = pending.finish(&downloads, |op| {
            let answer = call
                .call(&JsValue::NULL, &op_json(op).stringify())
                .map_err(|error| {
                    thrown = Some(error);
                    String::new()
                })?;
            let lines = json::parse(&answer).unwrap_or(Json::Null);
            Ok(lines
                .as_array()
                .unwrap_or(&[])
                .iter()
                .map(Json::to_js_string)
                .collect())
        });
        match finished {
            Ok(plan) => {
                self.applied = plan.applied;
                Ok(answer_json(plan.outcome.as_ref()).stringify())
            }
            Err(_) => {
                self.applied = Applied::default();
                Err(thrown.unwrap_or_else(|| JsValue::from_str("the plan failed")))
            }
        }
    }
}
