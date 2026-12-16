//! The module's calls for a setup: the preset files it needs, then what it equips, changes, unequips and drops.

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::js_number;

use crate::preferences::Preferences;
use crate::setup::{Group, Setup};
use crate::tables::{Category, SetupList, LISTS, MAX_GROUPS};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    pub module: bool,
    pub assets: Vec<f64>,
    pub unreadable: Vec<(f64, String)>,
    pub slots: Vec<(String, AppliedSlot)>,
    /// The preferences sent since the module's Hello (None: none, the module holds the defaults).
    pub preferences: Option<Preferences>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppliedSlot {
    pub category: u8,
    pub hand: u8,
    pub index: u8,
    pub file_id: f64,
    pub settings: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Stop,
    Start,
    /// `file`: the viewer record's file entry (`link`, `name`).
    Asset {
        file_id: f64,
        file: Json,
    },
    Unequip {
        category: u8,
        hand: u8,
        index: u8,
    },
    Equip {
        category: u8,
        hand: u8,
        index: u8,
        file_id: f64,
        settings: String,
    },
    Settings {
        category: u8,
        hand: u8,
        index: u8,
        settings: String,
    },
    DropAsset {
        file_id: f64,
    },
    /// The setup's preferences (BeatLeader's `setup.preferences` as JSON text) for Message::Preferences.
    Preferences {
        preferences: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub list: &'static str,
    pub index: u8,
    pub preset_id: f64,
    pub file_id: f64,
    pub file: Option<Json>,
    pub preset: Option<Json>,
    pub author: Option<Json>,
    pub drawn: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub slots: Vec<SlotInfo>,
    pub errors: Vec<String>,
}

impl Outcome {
    pub fn first_saber(&self) -> Option<&SlotInfo> {
        ["leftSabers", "rightSabers"].iter().find_map(|list| {
            self.slots
                .iter()
                .find(|slot| slot.list == *list && slot.drawn)
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub ops: Vec<Op>,
    pub applied: Applied,
    pub outcome: Option<Outcome>,
}

#[derive(Clone, Debug)]
pub enum Planned {
    Done(Plan),
    Fetch(Pending),
}

#[derive(Clone, Debug)]
struct Slotted {
    list: &'static SetupList,
    category: &'static Category,
    index: u8,
    preset_id: f64,
    file_id: f64,
    file: Json,
    preset: Option<Json>,
    author: Option<Json>,
    settings: String,
    key: String,
}

#[derive(Clone, Debug)]
pub struct Pending {
    /// The host loads the module while it fetches; a failed load changes nothing.
    pub fresh: bool,
    pub files: Vec<(f64, Json)>,
    state: Applied,
    left_out: Vec<(f64, String)>,
    slotted: Vec<Slotted>,
    errors: Vec<String>,
    preferences: Preferences,
}

/// The name an Asset's file goes to the module with ('' for none).
pub fn asset_name(file: &Json) -> String {
    match file.get("name") {
        None | Some(Json::Null) => String::new(),
        Some(name) => name.to_js_string(),
    }
}

/// The setup without the presets the portal doesn't have (`missing`: their ids and errors) and no record of is known,
/// and those presets' errors in the setup's order.
pub fn leave_out(
    setup: &Setup,
    missing: &[(f64, String)],
    known: impl Fn(f64) -> bool,
) -> (Setup, Vec<String>) {
    let gone: Vec<(f64, &str)> = setup
        .preset_ids()
        .into_iter()
        .filter(|&id| !known(id))
        .filter_map(|id| {
            let error = missing.iter().find(|(missing, _)| *missing == id)?;
            Some((id, error.1.as_str()))
        })
        .collect();
    let ids: Vec<f64> = gone.iter().map(|(id, _)| *id).collect();
    let errors = gone.iter().map(|(_, error)| (*error).to_owned()).collect();
    (setup.without_presets(&ids), errors)
}

/// The player's extension status (JSON) says the module failed, or can't be read: the next plan starts it over.
pub fn module_failed(status: &str) -> bool {
    match json::parse(status) {
        Ok(status) => !status.truthy() || status.get("failed").is_some_and(Json::truthy),
        Err(_) => true,
    }
}

fn stopped(module: bool, errors: Option<Vec<String>>) -> Plan {
    Plan {
        ops: if module { vec![Op::Stop] } else { Vec::new() },
        applied: Applied::default(),
        outcome: errors.map(|errors| Outcome {
            slots: Vec::new(),
            errors,
        }),
    }
}

pub fn plan(
    applied: &Applied,
    module_failed: bool,
    setup: &Setup,
    records: &[(f64, Result<Json, String>)],
) -> Planned {
    let groups: Vec<(&SetupList, u8, &Group)> = LISTS
        .iter()
        .zip(setup.lists.iter())
        .flat_map(|(list, groups)| {
            groups
                .iter()
                .take(MAX_GROUPS)
                .enumerate()
                .map(move |(index, group)| (list, index as u8, group))
        })
        .collect();
    let preferences = setup.preferences.clone().unwrap_or_default();
    // the base game effects follow the preferences only while the module runs
    let for_preferences = preferences.change_drawing();
    if groups.is_empty() && !for_preferences {
        return Planned::Done(stopped(applied.module, None));
    }
    let state = if applied.module && !module_failed {
        applied.clone()
    } else {
        Applied::default()
    };
    let mut errors = Vec::new();
    let mut found: Vec<(f64, &Json)> = Vec::new();
    let mut asked: Vec<f64> = Vec::new();
    for &(_, _, group) in &groups {
        if asked.contains(&group.preset_id) {
            continue;
        }
        asked.push(group.preset_id);
        match records.iter().find(|(id, _)| *id == group.preset_id) {
            Some((_, Ok(record))) => found.push((group.preset_id, record)),
            Some((_, Err(error))) => errors.push(error.clone()),
            None => {}
        }
    }
    let mut slotted: Vec<Slotted> = Vec::new();
    for &(list, index, group) in &groups {
        let Some(record) = found
            .iter()
            .find(|(id, _)| *id == group.preset_id)
            .map(|(_, record)| *record)
            .filter(|record| record.truthy())
        else {
            continue;
        };
        let files = record.get("files").and_then(Json::as_array).unwrap_or(&[]);
        let Some(file) = files
            .iter()
            .find(|file| file.get("id") == Some(&Json::Num(group.file_id)))
        else {
            errors.push(format!(
                "preset {} has no file {}",
                js_number(group.preset_id),
                js_number(group.file_id)
            ));
            continue;
        };
        let category = list.category();
        slotted.push(Slotted {
            list,
            category,
            index,
            preset_id: group.preset_id,
            file_id: group.file_id,
            file: file.clone(),
            preset: record.get("name").cloned(),
            author: record.get("author").cloned(),
            settings: group.settings_json(),
            key: format!("{}/{}/{}", category.ext, list.hand, index),
        });
    }
    if slotted.is_empty() && !for_preferences {
        return Planned::Done(stopped(state.module, Some(errors)));
    }
    let fresh = !state.module;
    let left_out = if fresh {
        Vec::new()
    } else {
        state.unreadable.clone()
    };
    let mut files: Vec<(f64, Json)> = Vec::new();
    let to_send = slotted.iter().filter(|slot| {
        (fresh || !state.assets.contains(&slot.file_id))
            && !left_out.iter().any(|(id, _)| *id == slot.file_id)
    });
    for slot in to_send {
        match files.iter_mut().find(|(id, _)| *id == slot.file_id) {
            Some(entry) => entry.1 = slot.file.clone(),
            None => files.push((slot.file_id, slot.file.clone())),
        }
    }
    Planned::Fetch(Pending {
        fresh,
        files,
        state,
        left_out,
        slotted,
        errors,
        preferences,
    })
}

impl Pending {
    /// `downloads[k]` is `files[k]`'s; `send` returns the Error log lines of the module's answer.
    pub fn finish(
        self,
        downloads: &[Result<(), String>],
        mut send: impl FnMut(&Op) -> Result<Vec<String>, String>,
    ) -> Result<Plan, String> {
        let Pending {
            fresh,
            files,
            mut state,
            mut left_out,
            slotted,
            mut errors,
            preferences,
        } = self;
        let mut ops = Vec::new();
        let mut run = |op: Op| {
            let answer = send(&op);
            ops.push(op);
            answer
        };
        if fresh {
            run(Op::Start)?;
            state = Applied {
                module: true,
                ..Applied::default()
            };
        }
        // the module's Hello starts from the defaults
        if *state
            .preferences
            .as_ref()
            .unwrap_or(&Preferences::default())
            != preferences
        {
            run(Op::Preferences {
                preferences: preferences.to_json().stringify(),
            })?;
            state.preferences = Some(preferences.clone());
        }
        for ((file_id, file), download) in files.into_iter().zip(downloads) {
            if let Err(error) = download {
                left_out.push((file_id, error.clone()));
                continue;
            }
            let log = run(Op::Asset { file_id, file })?;
            if !log.is_empty() {
                let error = log.join("; ");
                left_out.push((file_id, error.clone()));
                state.unreadable.push((file_id, error));
                continue;
            }
            if !state.assets.contains(&file_id) {
                state.assets.push(file_id);
            }
        }
        let failure = |file_id: f64| {
            left_out
                .iter()
                .find(|(id, _)| *id == file_id)
                .map(|(_, error)| error)
        };
        let mut lost: Vec<String> = Vec::new();
        for error in slotted.iter().filter_map(|slot| failure(slot.file_id)) {
            if !lost.contains(error) {
                lost.push(error.clone());
            }
        }
        errors.extend(lost);
        let kept: Vec<&Slotted> = slotted
            .iter()
            .filter(|slot| failure(slot.file_id).is_none())
            .collect();
        if kept.is_empty() && !preferences.change_drawing() {
            run(Op::Stop)?;
            let outcome = Outcome {
                slots: Vec::new(),
                errors,
            };
            return Ok(Plan {
                ops,
                applied: Applied::default(),
                outcome: Some(outcome),
            });
        }
        let is_kept = |key: &str| kept.iter().any(|slot| slot.key == key);
        let gone: Vec<AppliedSlot> = state
            .slots
            .iter()
            .filter(|(key, _)| !is_kept(key.as_str()))
            .map(|(_, was)| was.clone())
            .collect();
        state.slots.retain(|(key, _)| is_kept(key.as_str()));
        for was in gone {
            run(Op::Unequip {
                category: was.category,
                hand: was.hand,
                index: was.index,
            })?;
        }
        for slot in &kept {
            let now = AppliedSlot {
                category: slot.category.ext,
                hand: slot.list.hand,
                index: slot.index,
                file_id: slot.file_id,
                settings: slot.settings.clone(),
            };
            let (category, hand, index) = (now.category, now.hand, now.index);
            let equip = || Op::Equip {
                category,
                hand,
                index,
                file_id: slot.file_id,
                settings: slot.settings.clone(),
            };
            match state.slots.iter_mut().find(|(key, _)| *key == slot.key) {
                Some((_, was)) => {
                    if was.file_id != slot.file_id {
                        run(equip())?;
                    } else if was.settings != slot.settings {
                        run(Op::Settings {
                            category,
                            hand,
                            index,
                            settings: slot.settings.clone(),
                        })?;
                    }
                    *was = now;
                }
                None => {
                    run(equip())?;
                    state.slots.push((slot.key.clone(), now));
                }
            }
        }
        let held: Vec<f64> = state.slots.iter().map(|(_, slot)| slot.file_id).collect();
        let dropped: Vec<f64> = state
            .assets
            .iter()
            .copied()
            .filter(|id| !held.contains(id))
            .collect();
        state.assets.retain(|id| held.contains(id));
        for file_id in dropped {
            run(Op::DropAsset { file_id })?;
        }
        let slots = kept
            .iter()
            .map(|slot| SlotInfo {
                list: slot.list.key,
                index: slot.index,
                preset_id: slot.preset_id,
                file_id: slot.file_id,
                file: slot.file.get("name").cloned(),
                preset: slot.preset.clone(),
                author: slot.author.clone(),
                drawn: slot.category.drawn,
            })
            .collect();
        Ok(Plan {
            ops,
            applied: state,
            outcome: Some(Outcome { slots, errors }),
        })
    }
}
