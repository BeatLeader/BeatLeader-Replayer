use crate::level::time_rows::GameplayType;
use crate::Level;
use bsr_format::beatmap::ColorType;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// a = color
    Note,
    Bomb,
    /// a = color; the head and its links
    Chain,
    /// a = width
    Wall,
    /// a = color, b = tail beat
    Arc,
}

impl MarkKind {
    pub const fn code(self) -> u32 {
        match self {
            MarkKind::Note => 0,
            MarkKind::Bomb => 1,
            MarkKind::Chain => 2,
            MarkKind::Wall => 3,
            MarkKind::Arc => 4,
        }
    }

    pub const fn from_code(code: u32) -> Option<MarkKind> {
        match code {
            0 => Some(MarkKind::Note),
            1 => Some(MarkKind::Bomb),
            2 => Some(MarkKind::Chain),
            3 => Some(MarkKind::Wall),
            4 => Some(MarkKind::Arc),
            _ => None,
        }
    }
}

/// The map editor's selection on the level's objects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub note: Vec<bool>,
    pub obstacle: Vec<bool>,
    pub arc: Vec<bool>,
}

/// [`Marks::new`]'s input: per object [kind, beat, x, y, a, b].
pub const MARK_STRIDE: usize = 6;

type Key = (i64, i32, i32);

fn key(beat: f32, x: i32, y: i32) -> Key {
    ((beat * 1000.0).round() as i64, x, y)
}

fn color(c: ColorType) -> i32 {
    match c {
        ColorType::A => 0,
        ColorType::B => 1,
        ColorType::None => -1,
    }
}

fn by_key<T>(objects: impl Iterator<Item = (Key, T)>) -> HashMap<Key, Vec<T>> {
    let mut map: HashMap<Key, Vec<T>> = HashMap::new();
    for (k, object) in objects {
        map.entry(k).or_default().push(object);
    }
    map
}

fn at<T>(map: &HashMap<Key, Vec<T>>, k: Key) -> &[T] {
    map.get(&k).map_or(&[], Vec::as_slice)
}

impl Marks {
    /// Objects match by beat and their map position, as the editor saved them.
    pub fn new(level: &Level, items: &[f32]) -> Marks {
        let notes = by_key(
            level
                .notes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.gameplay != GameplayType::BurstSliderElement)
                .map(|(i, n)| (key(n.beat, n.line_index, n.line_layer), i)),
        );
        let chains = by_key(
            level
                .chains
                .iter()
                .map(|c| (key(c.beat, c.head_line_index, c.head_line_layer), c)),
        );
        let walls = by_key(
            level
                .obstacles
                .iter()
                .enumerate()
                .map(|(i, o)| (key(o.beat, o.line_index, o.line_layer), i)),
        );
        let arcs = by_key(
            level
                .arcs
                .iter()
                .enumerate()
                .map(|(i, a)| (key(a.beat, a.head_line_index, a.head_line_layer), i)),
        );
        let mut marks = Marks {
            note: vec![false; level.notes.len()],
            obstacle: vec![false; level.obstacles.len()],
            arc: vec![false; level.arcs.len()],
        };
        for &[kind, beat, x, y, a, b] in items.as_chunks::<MARK_STRIDE>().0 {
            let Some(kind) = MarkKind::from_code(kind as u32) else {
                continue;
            };
            let k = key(beat, x as i32, y as i32);
            match kind {
                MarkKind::Note | MarkKind::Bomb => {
                    for &i in at(&notes, k) {
                        let n = &level.notes[i];
                        let bomb = n.gameplay == GameplayType::Bomb;
                        if (kind == MarkKind::Bomb) == bomb && (bomb || color(n.color) == a as i32)
                        {
                            marks.note[i] = true;
                        }
                    }
                }
                MarkKind::Chain => {
                    for c in at(&chains, k) {
                        if color(c.color) == a as i32 {
                            for &i in c.head_note.iter().chain(&c.links) {
                                marks.note[i as usize] = true;
                            }
                        }
                    }
                }
                MarkKind::Wall => {
                    for &i in at(&walls, k) {
                        if level.obstacles[i].width == a as i32 {
                            marks.obstacle[i] = true;
                        }
                    }
                }
                MarkKind::Arc => {
                    for &i in at(&arcs, k) {
                        let c = &level.arcs[i];
                        if color(c.color) == a as i32 && key(c.tail_beat, 0, 0) == key(b, 0, 0) {
                            marks.arc[i] = true;
                        }
                    }
                }
            }
        }
        marks
    }

    pub fn count(&self) -> usize {
        [&self.note, &self.obstacle, &self.arc]
            .iter()
            .map(|l| l.iter().filter(|&&m| m).count())
            .sum()
    }
}
