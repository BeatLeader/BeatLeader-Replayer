use crate::number::js_trim;

pub const DIFFICULTIES: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

pub fn normalize_difficulty(name: &str) -> Option<&'static str> {
    match js_trim(name).to_lowercase().as_str() {
        "easy" => Some("Easy"),
        "normal" => Some("Normal"),
        "hard" => Some("Hard"),
        "expert" => Some("Expert"),
        "expertplus" | "expert+" | "e+" => Some("ExpertPlus"),
        _ => None,
    }
}

fn difficulty_index(name: &str) -> i32 {
    normalize_difficulty(name)
        .and_then(|known| {
            DIFFICULTIES
                .iter()
                .position(|difficulty| *difficulty == known)
        })
        .map_or(-1, |index| index as i32)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DifficultySet {
    pub characteristic: String,
    pub difficulties: Vec<Difficulty>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difficulty {
    pub difficulty: String,
    pub rank: i32,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub characteristic: String,
    pub difficulty: String,
    pub requested: bool,
}

pub fn pick_difficulty(
    sets: &[DifficultySet],
    mode: Option<&str>,
    difficulty: Option<&str>,
) -> Option<Pick> {
    let usable: Vec<&DifficultySet> = sets
        .iter()
        .filter(|set| !set.difficulties.is_empty())
        .collect();
    let first = *usable.first()?;
    let mode = mode.filter(|mode| !mode.is_empty());
    if let (Some(mode), Some(wanted)) = (mode, difficulty.and_then(normalize_difficulty)) {
        if let Some(set) = usable
            .iter()
            .find(|set| set.characteristic.eq_ignore_ascii_case(mode))
        {
            if let Some(found) = set
                .difficulties
                .iter()
                .find(|d| normalize_difficulty(&d.difficulty) == Some(wanted))
            {
                return Some(Pick {
                    characteristic: set.characteristic.clone(),
                    difficulty: found.difficulty.clone(),
                    requested: true,
                });
            }
        }
    }
    let set = usable
        .iter()
        .find(|set| set.characteristic.eq_ignore_ascii_case("standard"))
        .copied()
        .unwrap_or(first);
    let order = |d: &Difficulty| d.rank.max(0) * 10 + difficulty_index(&d.difficulty);
    // The page's reduce keeps the later one on ties.
    let hardest = set
        .difficulties
        .iter()
        .fold(&set.difficulties[0], |best, d| {
            if order(d) >= order(best) {
                d
            } else {
                best
            }
        });
    Some(Pick {
        characteristic: set.characteristic.clone(),
        difficulty: hardest.difficulty.clone(),
        requested: false,
    })
}

pub fn sets_from_beatsaver(diffs: &[(String, String, Option<String>)]) -> Vec<DifficultySet> {
    let mut sets: Vec<DifficultySet> = Vec::new();
    for (characteristic, difficulty, label) in diffs {
        let entry = Difficulty {
            difficulty: difficulty.clone(),
            rank: 2 * difficulty_index(difficulty) + 1,
            label: label.clone(),
        };
        match sets
            .iter_mut()
            .find(|set| &set.characteristic == characteristic)
        {
            Some(set) => set.difficulties.push(entry),
            None => sets.push(DifficultySet {
                characteristic: characteristic.clone(),
                difficulties: vec![entry],
            }),
        }
    }
    sets
}
