use std::str::FromStr;

use crate::hsv::Gameplay;

/// bsr-player's HIT_SCORE_RECORD.
pub const RECORD_LEN: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    Good,
    Bad,
    Miss,
    Bomb,
}

impl FromStr for HitKind {
    type Err = ();

    fn from_str(name: &str) -> Result<HitKind, ()> {
        Ok(match name {
            "good" => HitKind::Good,
            "bad" => HitKind::Bad,
            "miss" => HitKind::Miss,
            "bomb" => HitKind::Bomb,
            _ => return Err(()),
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ScoreDefinition {
    pub max_center: f64,
    pub min_before: f64,
    pub max_before: f64,
    pub min_after: f64,
    pub max_after: f64,
    pub fixed: f64,
}

#[derive(Clone, Debug)]
pub struct HitScoreRecord {
    pub kind: Option<HitKind>,
    pub gameplay: Option<Gameplay>,
    pub event: f64,
    pub spawn: f64,
    pub anim_start: f64,
    pub position: [f64; 3],
    pub rotation: [f64; 4],
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub after_spawn: f64,
    pub after_final: f64,
    pub finished: bool,
    pub finished_spawn: bool,
    pub definition: ScoreDefinition,
    pub cut_normal: [f64; 3],
    pub note_position: [f64; 3],
    pub cut_point: [f64; 3],
    pub saber_type_ok: bool,
    pub late: bool,
    pub ordinal: f64,
}

pub fn decode(records: &[f64], index: usize) -> HitScoreRecord {
    let fields = &records[index * RECORD_LEN..];
    let vector = |at: usize| [fields[at], fields[at + 1], fields[at + 2]];
    let flag = |at: usize| fields[at] > 0.5;
    let code = |at: usize| fields[at] as usize;
    HitScoreRecord {
        kind: [HitKind::Good, HitKind::Bad, HitKind::Miss, HitKind::Bomb]
            .get(code(0))
            .copied(),
        gameplay: [
            Gameplay::Normal,
            Gameplay::ChainHead,
            Gameplay::ChainLink,
            Gameplay::Bomb,
        ]
        .get(code(1))
        .copied(),
        event: fields[2],
        spawn: fields[3],
        anim_start: fields[4],
        position: vector(5),
        rotation: [fields[8], fields[9], fields[10], fields[11]],
        before: fields[12],
        center: fields[13],
        after: fields[14],
        after_spawn: fields[15],
        after_final: fields[16],
        finished: flag(17),
        finished_spawn: flag(18),
        definition: ScoreDefinition {
            max_center: fields[19],
            min_before: fields[20],
            max_before: fields[21],
            min_after: fields[22],
            max_after: fields[23],
            fixed: fields[24],
        },
        cut_normal: vector(25),
        note_position: vector(28),
        cut_point: vector(31),
        saber_type_ok: flag(34),
        late: flag(41),
        ordinal: fields[42],
    }
}
