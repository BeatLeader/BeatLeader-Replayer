//! BeatmapObjectsInTimeRowProcessor fed in the loaders' order

use bsr_format::beatmap::ColorType;
use glam::Vec2;

use crate::level::mapping_extensions::{processor_note_offset, Me};
use crate::unity_math::{d, signed_angle_to_line, st};

/// NoteData.GameplayType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameplayType {
    Normal,
    Bomb,
    BurstSliderHead,
    BurstSliderElement,
}

/// NoteData.ScoringType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoringType {
    Ignore,
    NoScore,
    Normal,
    ArcHead,
    ArcTail,
    ChainHead,
    ChainLink,
    ArcHeadArcTail,
    ChainHeadArcTail,
    ChainLinkArcHead,
    ChainHeadArcHead,
    ChainHeadArcHeadArcTail,
}

impl ScoringType {
    /// BeatLeader note ids carry `value + 2`.
    pub fn value(self) -> i32 {
        match self {
            ScoringType::Ignore => -1,
            ScoringType::NoScore => 0,
            ScoringType::Normal => 1,
            ScoringType::ArcHead => 2,
            ScoringType::ArcTail => 3,
            ScoringType::ChainHead => 4,
            ScoringType::ChainLink => 5,
            ScoringType::ArcHeadArcTail => 6,
            ScoringType::ChainHeadArcTail => 7,
            ScoringType::ChainLinkArcHead => 8,
            ScoringType::ChainHeadArcHead => 9,
            ScoringType::ChainHeadArcHeadArcTail => 10,
        }
    }

    pub fn from_value(v: i32) -> Option<ScoringType> {
        Some(match v {
            -1 => ScoringType::Ignore,
            0 => ScoringType::NoScore,
            1 => ScoringType::Normal,
            2 => ScoringType::ArcHead,
            3 => ScoringType::ArcTail,
            4 => ScoringType::ChainHead,
            5 => ScoringType::ChainLink,
            6 => ScoringType::ArcHeadArcTail,
            7 => ScoringType::ChainHeadArcTail,
            8 => ScoringType::ChainLinkArcHead,
            9 => ScoringType::ChainHeadArcHead,
            10 => ScoringType::ChainHeadArcHeadArcTail,
            _ => return None,
        })
    }
}

/// NoteCutDirection.None.
pub(crate) const CUT_NONE: i32 = 9;
/// NoteCutDirection.Any.
pub(crate) const CUT_ANY: i32 = 8;

/// NoteCutDirectionExtensions.Direction (the game's literal 0.7071 diagonals, not 1/√2).
#[allow(clippy::approx_constant)]
pub(crate) fn cut_direction_vector(dir: i32) -> Vec2 {
    match dir {
        2 => Vec2::new(-1.0, 0.0),
        3 => Vec2::new(1.0, 0.0),
        0 => Vec2::new(0.0, 1.0),
        1 => Vec2::new(0.0, -1.0),
        4 => Vec2::new(-0.7071, 0.7071),
        5 => Vec2::new(0.7071, 0.7071),
        6 => Vec2::new(-0.7071, -0.7071),
        7 => Vec2::new(0.7071, -0.7071),
        _ => Vec2::ZERO,
    }
}

/// NoteCutDirectionExtensions.RotationAngle (degrees; Any / None 0).
pub fn cut_direction_angle(dir: i32) -> f32 {
    match dir {
        2 => -90.0,
        3 => 90.0,
        0 => -180.0,
        1 => 0.0,
        4 => -135.0,
        5 => 135.0,
        6 => -45.0,
        7 => 45.0,
        _ => 0.0,
    }
}

/// NoteCutDirectionExtensions.IsMainDirection.
fn is_main_direction(dir: i32) -> bool {
    matches!(dir, 0..=3)
}

#[derive(Clone, Debug)]
pub struct RowNote {
    pub time: f32,
    pub line_index: i32,
    /// 0..=2; Mapping Extensions keeps other layers.
    pub layer: i32,
    pub color: ColorType,
    pub cut_direction: i32,
    pub before_jump_layer: i32,
    pub flip_line_index: i32,
    pub flip_y_side: f32,
    pub angle_offset: f32,
    pub gameplay: GameplayType,
    pub scoring: ScoringType,
    pub is_arc_head: bool,
    pub is_arc_tail: bool,
    pub time_to_prev_color_note: f32,
}

impl RowNote {
    /// NoteData.CreateBasicNoteData / CreateBombNoteData.
    pub fn new(
        time: f32,
        line_index: i32,
        layer: i32,
        color: ColorType,
        cut_direction: i32,
        angle_offset: f32,
        bomb: bool,
    ) -> RowNote {
        RowNote {
            time,
            line_index,
            layer,
            color: if bomb { ColorType::None } else { color },
            cut_direction: if bomb { CUT_NONE } else { cut_direction },
            before_jump_layer: layer,
            flip_line_index: line_index,
            flip_y_side: 0.0,
            angle_offset,
            gameplay: if bomb {
                GameplayType::Bomb
            } else {
                GameplayType::Normal
            },
            scoring: if bomb {
                ScoringType::NoScore
            } else {
                ScoringType::Normal
            },
            is_arc_head: false,
            is_arc_tail: false,
            time_to_prev_color_note: 0.0,
        }
    }

    /// NoteData.GetCutDirectionAngleOffsetForSlider.
    fn angle_offset_for_slider(&self) -> f32 {
        if self.cut_direction == CUT_ANY || self.cut_direction == CUT_NONE {
            0.0
        } else {
            self.angle_offset
        }
    }

    /// NoteData.ChangeToBurstSliderHead.
    fn change_to_burst_slider_head(&mut self) {
        self.scoring = ScoringType::ChainHead;
        self.gameplay = GameplayType::BurstSliderHead;
        if self.is_arc_tail && self.is_arc_head {
            self.scoring = ScoringType::ChainHeadArcHeadArcTail;
        } else if self.is_arc_head {
            self.scoring = ScoringType::ChainHeadArcHead;
        } else if self.is_arc_tail {
            self.scoring = ScoringType::ChainHeadArcTail;
        }
    }

    /// NoteData.MarkAsSliderHead.
    fn mark_as_slider_head(&mut self) {
        self.is_arc_head = true;
        self.scoring = ScoringType::ArcHead;
        let burst = self.gameplay == GameplayType::BurstSliderHead;
        if burst && self.is_arc_tail {
            self.scoring = ScoringType::ChainHeadArcHeadArcTail;
        } else if burst {
            self.scoring = ScoringType::ChainHeadArcHead;
        } else if self.is_arc_tail {
            self.scoring = ScoringType::ArcHeadArcTail;
        }
    }

    /// NoteData.MarkAsSliderTail.
    fn mark_as_slider_tail(&mut self) {
        self.is_arc_tail = true;
        self.scoring = ScoringType::ArcTail;
        let burst = self.gameplay == GameplayType::BurstSliderHead;
        if burst && self.is_arc_head {
            self.scoring = ScoringType::ChainHeadArcHeadArcTail;
        } else if burst {
            self.scoring = ScoringType::ChainHeadArcTail;
        } else if self.is_arc_head {
            self.scoring = ScoringType::ArcHeadArcTail;
        }
    }

    /// NoteData.SetNoteFlipToNote.
    fn set_flip_to(&mut self, target_line: i32, target_layer: i32) {
        self.flip_line_index = target_line;
        self.flip_y_side = if self.line_index > target_line {
            1.0
        } else {
            -1.0
        };
        if (self.line_index > target_line && self.layer < target_layer)
            || (self.line_index < target_line && self.layer > target_layer)
        {
            self.flip_y_side *= -1.0;
        }
    }
}

#[derive(Clone, Debug)]
pub struct RowSlider {
    pub burst: bool,
    pub time: f32,
    pub tail_time: f32,
    pub head_line: i32,
    pub head_layer: i32,
    pub tail_line: i32,
    pub tail_layer: i32,
    pub has_head_note: bool,
    pub head_before_jump_layer: i32,
    pub head_angle_offset: f32,
    pub has_tail_note: bool,
    pub tail_before_jump_layer: i32,
    pub tail_angle_offset: f32,
    pub head_note: Option<u32>,
    pub tail_note: Option<u32>,
}

impl RowSlider {
    /// SliderData.CreateSliderData / CreateBurstSliderData.
    pub fn new(
        burst: bool,
        time: f32,
        tail_time: f32,
        head: (i32, i32),
        tail: (i32, i32),
    ) -> RowSlider {
        RowSlider {
            burst,
            time,
            tail_time,
            head_line: head.0,
            head_layer: head.1,
            tail_line: tail.0,
            tail_layer: tail.1,
            has_head_note: false,
            head_before_jump_layer: head.1,
            head_angle_offset: 0.0,
            has_tail_note: false,
            tail_before_jump_layer: tail.1,
            tail_angle_offset: 0.0,
            head_note: None,
            tail_note: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowItem {
    Note(u32),
    Slider(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SliceItem {
    Note(u32),
    Slider(u32),
    /// SliderTailData: a slider's tail joining the slice its tail time falls in.
    Tail(u32),
}

const TIME_ROW_EPSILON: f32 = 0.001;
const MAX_NOTES_ALIGNMENT_ANGLE: f32 = 40.0;

#[derive(Default)]
struct Slice {
    time: Option<f32>,
    previous: Option<f32>,
    items: Vec<SliceItem>,
}

impl Slice {
    fn time(&self) -> f32 {
        self.time.unwrap_or(-1.0)
    }

    /// TimeSliceContainer.Add's test.
    fn starts_new(&self, item_time: f32) -> bool {
        d(item_time) > d(self.time()) + d(TIME_ROW_EPSILON)
    }
}

struct Processor<'a> {
    notes: &'a mut [RowNote],
    sliders: &'a mut [RowSlider],
    color_notes: Slice,
    /// ColorA, ColorB, None.
    by_color: [Slice; 3],
    all: Slice,
    unprocessed_tails: Vec<u32>,
    /// Noodle's transpiler returns before the slider processing
    vanilla_sliders: bool,
    me: Me,
}

fn color_slot(c: ColorType) -> usize {
    match c {
        ColorType::A => 0,
        ColorType::B => 1,
        ColorType::None => 2,
    }
}

impl Processor<'_> {
    fn process_note(&mut self, n: u32) {
        let (time, color, dir) = {
            let note = &self.notes[n as usize];
            (note.time, note.color, note.cut_direction)
        };
        if color != ColorType::None && dir != CUT_NONE {
            if self.color_notes.starts_new(time) {
                self.finish_color_notes();
                self.color_notes.previous = self.color_notes.time;
                self.color_notes.time = Some(time);
            }
            self.color_notes.items.push(SliceItem::Note(n));
            let previous = self.color_notes.previous.unwrap_or(-1.0);
            self.notes[n as usize].time_to_prev_color_note = st(d(time) - d(previous));
        }
        let slot = color_slot(color);
        if self.by_color[slot].starts_new(time) {
            self.finish_by_color(slot);
            self.by_color[slot].time = Some(time);
        }
        self.by_color[slot].items.push(SliceItem::Note(n));
        self.add_all(SliceItem::Note(n), time);
    }

    fn process_slider(&mut self, s: u32) {
        let time = self.sliders[s as usize].time;
        self.add_all(SliceItem::Slider(s), time);
        let tail = self.sliders[s as usize].tail_time;
        let at = self
            .unprocessed_tails
            .iter()
            .position(|&t| self.sliders[t as usize].tail_time > tail);
        match at {
            Some(i) => self.unprocessed_tails.insert(i, s),
            None => self.unprocessed_tails.push(s),
        }
    }

    fn add_all(&mut self, item: SliceItem, time: f32) {
        if self.all.starts_new(time) {
            self.finish_all();
            self.all.time = Some(time);
            self.start_all(time);
        }
        self.all.items.push(item);
    }

    fn start_all(&mut self, time: f32) {
        while let Some(&t) = self.unprocessed_tails.first() {
            if d(self.sliders[t as usize].tail_time) < d(time) - d(TIME_ROW_EPSILON) {
                self.unprocessed_tails.remove(0);
            } else {
                break;
            }
        }
        while let Some(&t) = self.unprocessed_tails.first() {
            if (d(self.sliders[t as usize].tail_time) - d(time)).abs() < d(TIME_ROW_EPSILON) {
                self.all.items.push(SliceItem::Tail(t));
                self.unprocessed_tails.remove(0);
            } else {
                break;
            }
        }
    }

    fn finish_all(&mut self) {
        if self.all.items.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.all.items);
        let notes: Vec<u32> = items
            .iter()
            .filter_map(|i| {
                if let SliceItem::Note(n) = i {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        let sliders: Vec<u32> = items
            .iter()
            .filter_map(|i| {
                if let SliceItem::Slider(s) = i {
                    Some(*s)
                } else {
                    None
                }
            })
            .collect();
        let tails: Vec<u32> = items
            .iter()
            .filter_map(|i| {
                if let SliceItem::Tail(s) = i {
                    Some(*s)
                } else {
                    None
                }
            })
            .collect();

        let mut columns: Vec<(i32, Vec<u32>)> = Vec::new();
        for &n in &notes {
            let (line, layer) = (
                self.notes[n as usize].line_index,
                self.notes[n as usize].layer,
            );
            let col = match columns.iter_mut().find(|c| c.0 == line) {
                Some(c) => c,
                None => {
                    columns.push((line, Vec::new()));
                    columns.last_mut().unwrap()
                }
            };
            let at = col
                .1
                .iter()
                .position(|&m| self.notes[m as usize].layer > layer);
            match at {
                Some(i) => col.1.insert(i, n),
                None => col.1.push(n),
            }
        }
        for (_, col) in &columns {
            for (i, &n) in col.iter().enumerate() {
                self.notes[n as usize].before_jump_layer = i as i32;
            }
        }
        if !self.vanilla_sliders {
            return;
        }

        for &s in &sliders {
            for &n in &notes {
                let (sl, nt) = (&self.sliders[s as usize], &self.notes[n as usize]);
                if sl.head_line == nt.line_index && sl.head_layer == nt.layer {
                    let bj = nt.before_jump_layer;
                    let burst = sl.burst;
                    let angle = nt.angle_offset_for_slider();
                    let sl = &mut self.sliders[s as usize];
                    sl.has_head_note = true;
                    sl.head_before_jump_layer = bj;
                    if sl.head_note.is_none() {
                        sl.head_note = Some(n);
                    }
                    if burst {
                        self.notes[n as usize].change_to_burst_slider_head();
                        continue;
                    }
                    sl.head_angle_offset = angle;
                    self.notes[n as usize].mark_as_slider_head();
                }
            }
        }
        for &s4 in &sliders {
            for &s5 in &sliders {
                if s4 != s5 && self.head_on_burst_tail(s4, s5) {
                    let bj = self.sliders[s5 as usize].tail_before_jump_layer;
                    let sl = &mut self.sliders[s4 as usize];
                    sl.has_head_note = true;
                    sl.head_before_jump_layer = bj;
                }
            }
            for &t in &tails {
                if self.head_on_burst_tail(s4, t) {
                    let bj = self.sliders[t as usize].tail_before_jump_layer;
                    let sl = &mut self.sliders[s4 as usize];
                    sl.has_head_note = true;
                    sl.head_before_jump_layer = bj;
                }
            }
        }
        for &t in &tails {
            for &n in &notes {
                let (sl, nt) = (&self.sliders[t as usize], &self.notes[n as usize]);
                if sl.tail_line == nt.line_index && sl.tail_layer == nt.layer {
                    let bj = nt.before_jump_layer;
                    let angle = nt.angle_offset_for_slider();
                    let sl = &mut self.sliders[t as usize];
                    sl.has_tail_note = true;
                    sl.tail_before_jump_layer = bj;
                    sl.tail_angle_offset = angle;
                    if sl.tail_note.is_none() {
                        sl.tail_note = Some(n);
                    }
                    self.notes[n as usize].mark_as_slider_tail();
                }
            }
        }
    }

    /// SliderHeadPositionOverlapsWithBurstTail.
    fn head_on_burst_tail(&self, slider: u32, tail_of: u32) -> bool {
        let (a, b) = (
            &self.sliders[slider as usize],
            &self.sliders[tail_of as usize],
        );
        !a.burst && b.burst && a.head_line == b.tail_line && a.head_layer == b.tail_layer
    }

    fn finish_color_notes(&mut self) {
        if self.color_notes.items.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.color_notes.items);
        let row_time = self.color_notes.time();
        let all_same_row = (d(self.all.time()) - d(row_time)).abs() < d(TIME_ROW_EPSILON);
        let row_has_slider = all_same_row
            && self
                .all
                .items
                .iter()
                .any(|i| matches!(i, SliceItem::Slider(_) | SliceItem::Tail(_)));
        let tail_in_row = self.unprocessed_tails.iter().any(|&t| {
            (d(self.sliders[t as usize].tail_time) - d(row_time)).abs() < d(TIME_ROW_EPSILON)
        });
        if items.len() == 2 && !row_has_slider && !tail_in_row {
            let (SliceItem::Note(a), SliceItem::Note(b)) = (items[0], items[1]) else {
                return;
            };
            let (na, nb) = (&self.notes[a as usize], &self.notes[b as usize]);
            if na.color != nb.color
                && ((na.color == ColorType::A && na.line_index > nb.line_index)
                    || (na.color == ColorType::B && na.line_index < nb.line_index))
            {
                let (la, ya, lb, yb) = (na.line_index, na.layer, nb.line_index, nb.layer);
                self.notes[a as usize].set_flip_to(lb, yb);
                self.notes[b as usize].set_flip_to(la, ya);
            }
        }
    }

    fn finish_by_color(&mut self, slot: usize) {
        let items = std::mem::take(&mut self.by_color[slot].items);
        if items.len() != 2 {
            return;
        }
        let (SliceItem::Note(a), SliceItem::Note(b)) = (items[0], items[1]) else {
            return;
        };
        let (da, db) = (
            self.notes[a as usize].cut_direction,
            self.notes[b as usize].cut_direction,
        );
        if da != db && da != CUT_ANY && db != CUT_ANY {
            return;
        }
        let (n3, n4) = if da != CUT_ANY { (a, b) } else { (b, a) };
        let (d3, d4) = (
            self.notes[n3 as usize].cut_direction,
            self.notes[n4 as usize].cut_direction,
        );
        let me = self.me;
        let offset = |n: &RowNote| processor_note_offset(me, n.line_index, n.layer);
        let line = offset(&self.notes[n4 as usize]) - offset(&self.notes[n3 as usize]);
        let dir = if d3 == CUT_ANY {
            Vec2::new(0.0, 1.0)
        } else {
            cut_direction_vector(d3)
        };
        let num = signed_angle_to_line(dir, line);
        if d4 == CUT_ANY && d3 == CUT_ANY {
            self.notes[n3 as usize].angle_offset = num;
            self.notes[n4 as usize].angle_offset = num;
        } else if num.abs() <= MAX_NOTES_ALIGNMENT_ANGLE {
            self.notes[n3 as usize].angle_offset = num;
            self.notes[n4 as usize].angle_offset = if d4 == CUT_ANY && !is_main_direction(d3) {
                num + 45.0
            } else {
                num
            };
        }
    }

    /// ProcessAllRemainingData.
    fn finish(&mut self) {
        self.finish_color_notes();
        for slot in 0..3 {
            self.finish_by_color(slot);
        }
        self.finish_all();
        self.unprocessed_tails.clear();
    }
}

pub fn process(notes: &mut [RowNote], sliders: &mut [RowSlider], order: &[RowItem]) {
    process_with(notes, sliders, order, true, Me::default());
}

/// `vanilla_sliders` false = Noodle's transpiled processor (no slider matching).
pub(crate) fn process_with(
    notes: &mut [RowNote],
    sliders: &mut [RowSlider],
    order: &[RowItem],
    vanilla_sliders: bool,
    me: Me,
) {
    let mut p = Processor {
        notes,
        sliders,
        color_notes: Slice::default(),
        by_color: Default::default(),
        all: Slice::default(),
        unprocessed_tails: Vec::new(),
        vanilla_sliders,
        me,
    };
    for &item in order {
        match item {
            RowItem::Note(n) => p.process_note(n),
            RowItem::Slider(s) => p.process_slider(s),
        }
    }
    p.finish();
}

/// No Arrows feeds the dots it made of the arrows to a fresh processor it never finishes: the pairs
/// line up again as dots, but for the last row of each colour.
pub(crate) fn realign_dots(notes: &mut [RowNote], me: Me) {
    let mut order: Vec<u32> = (0..notes.len() as u32)
        .filter(|&n| notes[n as usize].color != ColorType::None)
        .collect();
    order.sort_by(|&a, &b| notes[a as usize].time.total_cmp(&notes[b as usize].time));
    let mut p = Processor {
        notes,
        sliders: &mut [],
        color_notes: Slice::default(),
        by_color: Default::default(),
        all: Slice::default(),
        unprocessed_tails: Vec::new(),
        vanilla_sliders: false,
        me,
    };
    for n in order {
        let note = &p.notes[n as usize];
        let (slot, time) = (color_slot(note.color), note.time);
        if p.by_color[slot].starts_new(time) {
            p.finish_by_color(slot);
            p.by_color[slot].time = Some(time);
        }
        p.by_color[slot].items.push(SliceItem::Note(n));
    }
}

/// MultipleSortedBeatmapObjectsListsEnumerator
pub(crate) fn feed_order(lists: &[(Vec<f32>, Vec<RowItem>)]) -> Vec<RowItem> {
    struct Node<'a> {
        beats: &'a [f32],
        items: &'a [RowItem],
        idx: usize,
        ins: u64,
    }
    let mut nodes: Vec<Node> = Vec::new();
    for (k, (beats, items)) in lists.iter().enumerate() {
        if !items.is_empty() {
            nodes.push(Node {
                beats,
                items,
                idx: 0,
                ins: k as u64,
            });
        }
    }
    let mut insertion = nodes.len() as u64;
    let total: usize = lists.iter().map(|l| l.1.len()).sum();
    let mut out = Vec::with_capacity(total);
    while !nodes.is_empty() {
        let mut best = 0;
        for k in 1..nodes.len() {
            let (a, b) = (&nodes[k], &nodes[best]);
            let (pa, pb) = (a.beats[a.idx], b.beats[b.idx]);
            if pa < pb || (pa == pb && a.ins < b.ins) {
                best = k;
            }
        }
        let node = &mut nodes[best];
        out.push(node.items[node.idx]);
        node.idx += 1;
        if node.idx < node.items.len() {
            node.ins = insertion;
            insertion += 1;
        } else {
            nodes.remove(best);
        }
    }
    out
}

mod noodle;
#[cfg(test)]
mod tests;
pub(crate) use noodle::process_noodle;
pub use noodle::{NoodleRowNote, NoodleRowSlider};
