//! BeatmapObjectsInTimeRowProcessor and the order the loaders feed it (MultipleSortedBeatmapObjectsListsEnumerator: a
//! stable priority queue keyed by beat over the per-type lists).
//!
//! Items group into time slices (a new slice starts with the first item more than 1 ms later). When a slice finishes:
//! - per column, the notes sorted by layer get their before-jump layer = their index;
//! - a slider whose head (tail) sits on a note gets hasHeadNote (hasTailNote), the note's before-jump layer and (arcs)
//!   its angle offset; the note becomes an arc or chain head;
//! - two notes of one colour snap their angle offsets to the line between them;
//! - two notes of different colours crossing each other flip (rabbit jump), unless the row holds a slider.
//!
//! An arc end sees its note's SNAPPED angle only when that note's colour slice finished first; the same event order
//! gives this.

use bsr_format::beatmap::ColorType;
use glam::Vec2;

use crate::mapping_extensions::{processor_note_offset, Me};
use crate::umath::{d, signed_angle_to_line, st};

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
pub const CUT_NONE: i32 = 9;
/// NoteCutDirection.Any.
pub const CUT_ANY: i32 = 8;

/// NoteCutDirectionExtensions.Direction (the game's literal 0.7071 diagonals, not 1/√2).
#[allow(clippy::approx_constant)]
pub fn cut_direction_vector(dir: i32) -> Vec2 {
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

/// One NoteData as the processor sees and changes it.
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
    /// The note's time minus the previous colour-note time slice's (-1 before the first); 0 for bombs.
    pub time_to_prev_color_note: f32,
}

impl RowNote {
    /// NoteData.CreateBasicNoteData / CreateBombNoteData.
    pub fn new(time: f32, line_index: i32, layer: i32, color: ColorType, cut_direction: i32, angle_offset: f32, bomb: bool) -> RowNote {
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
            gameplay: if bomb { GameplayType::Bomb } else { GameplayType::Normal },
            scoring: if bomb { ScoringType::NoScore } else { ScoringType::Normal },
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
        self.flip_y_side = if self.line_index > target_line { 1.0 } else { -1.0 };
        if (self.line_index > target_line && self.layer < target_layer) || (self.line_index < target_line && self.layer > target_layer) {
            self.flip_y_side *= -1.0;
        }
    }
}

/// One SliderData (arc or chain) as the processor sees and changes it.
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
    /// The (first) note on the head position in the head's time row.
    pub head_note: Option<u32>,
    pub tail_note: Option<u32>,
}

impl RowSlider {
    /// SliderData.CreateSliderData / CreateBurstSliderData.
    pub fn new(burst: bool, time: f32, tail_time: f32, head: (i32, i32), tail: (i32, i32)) -> RowSlider {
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

/// kTimeRowEpsilon.
const TIME_ROW_EPSILON: f32 = 0.001;
/// kMaxNotesAlignmentAngle.
const MAX_NOTES_ALIGNMENT_ANGLE: f32 = 40.0;

#[derive(Default)]
struct Slice {
    time: Option<f32>,
    /// previousTimeSliceTime (None = -1).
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
    /// Noodle's transpiler returns before the slider processing (its postfix matches sliders on the custom coordinates).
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
        let at = self.unprocessed_tails.iter().position(|&t| self.sliders[t as usize].tail_time > tail);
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

    /// A new slice of all items: drop the tails left behind, pull in the tails of this row.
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

    /// A finished slice of all items.
    fn finish_all(&mut self) {
        if self.all.items.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.all.items);
        let notes: Vec<u32> = items.iter().filter_map(|i| if let SliceItem::Note(n) = i { Some(*n) } else { None }).collect();
        let sliders: Vec<u32> = items.iter().filter_map(|i| if let SliceItem::Slider(s) = i { Some(*s) } else { None }).collect();
        let tails: Vec<u32> = items.iter().filter_map(|i| if let SliceItem::Tail(s) = i { Some(*s) } else { None }).collect();

        // columns: each note inserted before the first with a higher layer; its index is its before-jump layer
        let mut columns: Vec<(i32, Vec<u32>)> = Vec::new();
        for &n in &notes {
            let (line, layer) = (self.notes[n as usize].line_index, self.notes[n as usize].layer);
            let col = match columns.iter_mut().find(|c| c.0 == line) {
                Some(c) => c,
                None => {
                    columns.push((line, Vec::new()));
                    columns.last_mut().unwrap()
                }
            };
            let at = col.1.iter().position(|&m| self.notes[m as usize].layer > layer);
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

        // slider heads on notes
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
        // arc heads on chain tails (a chain in this row, or a chain tail queued into this row)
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
        // slider tails on notes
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
        let (a, b) = (&self.sliders[slider as usize], &self.sliders[tail_of as usize]);
        !a.burst && b.burst && a.head_line == b.tail_line && a.head_layer == b.tail_layer
    }

    /// The rabbit-jump flip of two crossing notes of different colours, unless the row holds a slider (or a tail).
    fn finish_color_notes(&mut self) {
        if self.color_notes.items.is_empty() {
            return;
        }
        let items = std::mem::take(&mut self.color_notes.items);
        let row_time = self.color_notes.time();
        let all_same_row = (d(self.all.time()) - d(row_time)).abs() < d(TIME_ROW_EPSILON);
        let row_has_slider = all_same_row && self.all.items.iter().any(|i| matches!(i, SliceItem::Slider(_) | SliceItem::Tail(_)));
        let tail_in_row = self.unprocessed_tails.iter().any(|&t| (d(self.sliders[t as usize].tail_time) - d(row_time)).abs() < d(TIME_ROW_EPSILON));
        if items.len() == 2 && !row_has_slider && !tail_in_row {
            let (SliceItem::Note(a), SliceItem::Note(b)) = (items[0], items[1]) else { return };
            let (na, nb) = (&self.notes[a as usize], &self.notes[b as usize]);
            if na.color != nb.color
                && ((na.color == ColorType::A && na.line_index > nb.line_index) || (na.color == ColorType::B && na.line_index < nb.line_index))
            {
                let (la, ya, lb, yb) = (na.line_index, na.layer, nb.line_index, nb.layer);
                self.notes[a as usize].set_flip_to(lb, yb);
                self.notes[b as usize].set_flip_to(la, ya);
            }
        }
    }

    /// Two notes of one colour snap to the line between them.
    fn finish_by_color(&mut self, slot: usize) {
        let items = std::mem::take(&mut self.by_color[slot].items);
        if items.len() != 2 {
            return;
        }
        let (SliceItem::Note(a), SliceItem::Note(b)) = (items[0], items[1]) else { return };
        let (da, db) = (self.notes[a as usize].cut_direction, self.notes[b as usize].cut_direction);
        if da != db && da != CUT_ANY && db != CUT_ANY {
            return;
        }
        let (n3, n4) = if da != CUT_ANY { (a, b) } else { (b, a) };
        let (d3, d4) = (self.notes[n3 as usize].cut_direction, self.notes[n4 as usize].cut_direction);
        let me = self.me;
        let offset = |n: &RowNote| processor_note_offset(me, n.line_index, n.layer);
        let line = offset(&self.notes[n4 as usize]) - offset(&self.notes[n3 as usize]);
        let dir = if d3 == CUT_ANY { Vec2::new(0.0, 1.0) } else { cut_direction_vector(d3) };
        let num = signed_angle_to_line(dir, line);
        if d4 == CUT_ANY && d3 == CUT_ANY {
            self.notes[n3 as usize].angle_offset = num;
            self.notes[n4 as usize].angle_offset = num;
        } else if num.abs() <= MAX_NOTES_ALIGNMENT_ANGLE {
            self.notes[n3 as usize].angle_offset = num;
            self.notes[n4 as usize].angle_offset = if d4 == CUT_ANY && !is_main_direction(d3) { num + 45.0 } else { num };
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

/// Runs the processor over `order` (see [`feed_order`]).
pub fn process(notes: &mut [RowNote], sliders: &mut [RowSlider], order: &[RowItem]) {
    process_with(notes, sliders, order, true, Me::default());
}

/// `vanilla_sliders` false = Noodle's transpiled processor (no slider matching). The columns are keyed by the exact
/// line index, which is also what Mapping Extensions leaves for lanes outside 0..=3.
pub fn process_with(notes: &mut [RowNote], sliders: &mut [RowSlider], order: &[RowItem], vanilla_sliders: bool, me: Me) {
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

/// Noodle's per-note results of ProcessNotesNoodleDataInTimeRow (the NE_* internal customData).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoodleRowNote {
    /// Custom coordinates: x relative to the centre, y the layer.
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub flip: [Option<f32>; 2],
    /// NE_startNoteLineLayer: the note's rank in its column (custom x), by custom layer.
    pub start_layer: f32,
    pub flip_line_index: f32,
    pub flip_y_side: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoodleRowSlider {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub tail_x: Option<f32>,
    pub tail_y: Option<f32>,
    pub start_layer: f32,
    pub tail_start_layer: f32,
}

/// Mathf.Approximately.
fn approx(a: f32, b: f32) -> bool {
    (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(f32::MIN_POSITIVE * 8.0)
}

/// ProcessNotesNoodleDataInTimeRow over the time rows of `order` (after [`process_with`] without slider matching):
/// crossing notes of different colours flip to each other's custom lane; columns keyed by the custom x ranked by the
/// custom layer give NE_startNoteLineLayer; slider heads / tails match on the custom coordinates.
pub fn process_noodle(notes: &mut [RowNote], sliders: &mut [RowSlider], ne_notes: &mut [NoodleRowNote], ne_sliders: &mut [NoodleRowSlider], order: &[RowItem]) {
    // numberOfLines / 2
    const OFFSET: f32 = 2.0;
    let nx = |ne: &NoodleRowNote, n: &RowNote| ne.x.map(|x| x + OFFSET).unwrap_or(n.line_index as f32);
    let ny = |ne: &NoodleRowNote, n: &RowNote| ne.y.unwrap_or(n.layer as f32);
    let head_xy = |sl: &RowSlider, ne: &NoodleRowSlider| (ne.x.map(|x| x + OFFSET).unwrap_or(sl.head_line as f32), ne.y.unwrap_or(sl.head_layer as f32));
    let tail_xy = |sl: &RowSlider, ne: &NoodleRowSlider| (ne.tail_x.map(|x| x + OFFSET).unwrap_or(sl.tail_line as f32), ne.tail_y.unwrap_or(sl.tail_layer as f32));
    // rows in feed order (a new row once an item is past the row time + kTimeRowEpsilon)
    let mut rows: Vec<(f32, Vec<RowItem>)> = Vec::new();
    for &item in order {
        let t = match item {
            RowItem::Note(n) => notes[n as usize].time,
            RowItem::Slider(s) => sliders[s as usize].time,
        };
        match rows.last_mut() {
            Some((rt, items)) if !(d(t) > d(*rt) + d(TIME_ROW_EPSILON)) => items.push(item),
            _ => rows.push((t, vec![item])),
        }
    }
    let mut set_flip = vec![false; notes.len()];
    for (row_t, items) in &rows {
        let row_notes: Vec<u32> = items.iter().filter_map(|i| if let RowItem::Note(n) = i { Some(*n) } else { None }).collect();
        let row_sliders: Vec<u32> = items.iter().filter_map(|i| if let RowItem::Slider(s) = i { Some(*s) } else { None }).collect();
        // ProcessColorNotesInTimeRowPatch: exactly two color notes, different colours crossing
        let color: Vec<u32> = row_notes.iter().copied().filter(|&n| notes[n as usize].color != ColorType::None && notes[n as usize].cut_direction != CUT_NONE).collect();
        if color.len() == 2 {
            let (a, b) = (color[0] as usize, color[1] as usize);
            let li = [nx(&ne_notes[a], &notes[a]), nx(&ne_notes[b], &notes[b])];
            let ll = [ny(&ne_notes[a], &notes[a]), ny(&ne_notes[b], &notes[b])];
            let (ca, cb) = (notes[a].color, notes[b].color);
            if ca != cb && ((ca == ColorType::A && li[0] > li[1]) || (ca == ColorType::B && li[0] < li[1])) {
                for (i, &n) in [a, b].iter().enumerate() {
                    ne_notes[n].flip_line_index = li[1 - i];
                    let mut side = if li[i] > li[1 - i] { 1.0 } else { -1.0 };
                    if (li[i] > li[1 - i] && ll[i] < ll[1 - i]) || (li[i] < li[1 - i] && ll[i] > ll[1 - i]) {
                        side *= -1.0;
                    }
                    ne_notes[n].flip_y_side = side;
                    set_flip[n] = true;
                }
            }
        }
        // columns by custom x, each note inserted before the first with a higher custom layer
        let mut columns: Vec<(f32, Vec<u32>)> = Vec::new();
        for &n in &row_notes {
            let (x, y) = (nx(&ne_notes[n as usize], &notes[n as usize]), ny(&ne_notes[n as usize], &notes[n as usize]));
            let ci = match columns.iter().position(|c| c.0 == x) {
                Some(i) => i,
                None => {
                    columns.push((x, Vec::new()));
                    columns.len() - 1
                }
            };
            let col = &mut columns[ci].1;
            let at = col.iter().position(|&m| ny(&ne_notes[m as usize], &notes[m as usize]) > y);
            match at {
                Some(i) => col.insert(i, n),
                None => col.push(n),
            }
            let ne = &mut ne_notes[n as usize];
            if ne.flip[0].is_some() || ne.flip[1].is_some() {
                if let Some(fx) = ne.flip[0] {
                    ne.flip_line_index = fx + OFFSET;
                }
                if let Some(fy) = ne.flip[1] {
                    ne.flip_y_side = fy;
                }
                set_flip[n as usize] = true;
            } else if !set_flip[n as usize] {
                ne.flip_line_index = x;
                ne.flip_y_side = 0.0;
                set_flip[n as usize] = true;
            }
        }
        for (_, col) in &columns {
            for (i, &n) in col.iter().enumerate() {
                ne_notes[n as usize].start_layer = i as f32;
            }
        }
        // slider heads on notes
        for &s in &row_sliders {
            let (hx, hy) = head_xy(&sliders[s as usize], &ne_sliders[s as usize]);
            for &n in &row_notes {
                let (x, y) = (nx(&ne_notes[n as usize], &notes[n as usize]), ny(&ne_notes[n as usize], &notes[n as usize]));
                if !approx(hx, x) || !approx(hy, y) {
                    continue;
                }
                sliders[s as usize].has_head_note = true;
                if sliders[s as usize].head_note.is_none() {
                    sliders[s as usize].head_note = Some(n);
                }
                ne_sliders[s as usize].start_layer = ne_notes[n as usize].start_layer;
                if sliders[s as usize].burst {
                    // not ported: NE's head-angle alignment toward the chain's tail
                    notes[n as usize].change_to_burst_slider_head();
                } else {
                    // mod omission not ported: NE's replacement drops the arc head's angle offset
                    sliders[s as usize].head_angle_offset = notes[n as usize].angle_offset_for_slider();
                    notes[n as usize].mark_as_slider_head();
                }
            }
        }
        // arc heads on chain tails of the row
        let tails_in_row: Vec<u32> = (0..sliders.len() as u32).filter(|&t| (d(sliders[t as usize].tail_time) - d(*row_t)).abs() < d(TIME_ROW_EPSILON)).collect();
        for &s in &row_sliders {
            if sliders[s as usize].burst {
                continue;
            }
            let (hx, hy) = head_xy(&sliders[s as usize], &ne_sliders[s as usize]);
            for &t in row_sliders.iter().chain(&tails_in_row) {
                if t == s || !sliders[t as usize].burst {
                    continue;
                }
                let nt = ne_sliders[t as usize];
                let (tx, ty) = tail_xy(&sliders[t as usize], &nt);
                if approx(hx, tx) && approx(hy, ty) {
                    sliders[s as usize].has_head_note = true;
                    sliders[s as usize].head_before_jump_layer = nt.tail_start_layer as i32;
                }
            }
        }
        // slider tails on notes
        for &t in &tails_in_row {
            let (tx, ty) = tail_xy(&sliders[t as usize], &ne_sliders[t as usize]);
            for &n in &row_notes {
                let (x, y) = (nx(&ne_notes[n as usize], &notes[n as usize]), ny(&ne_notes[n as usize], &notes[n as usize]));
                if !approx(tx, x) || !approx(ty, y) {
                    continue;
                }
                let bj = notes[n as usize].before_jump_layer;
                let angle = notes[n as usize].angle_offset_for_slider();
                let sl = &mut sliders[t as usize];
                sl.has_tail_note = true;
                sl.tail_before_jump_layer = bj;
                sl.tail_angle_offset = angle;
                if sl.tail_note.is_none() {
                    sl.tail_note = Some(n);
                }
                ne_sliders[t as usize].tail_start_layer = ne_notes[n as usize].start_layer;
                notes[n as usize].mark_as_slider_tail();
            }
        }
    }
}

/// MultipleSortedBeatmapObjectsListsEnumerator: merges `(beats, items)` lists through a StablePriorityQueue keyed by
/// beat; ties go by (re-)enqueue order, and a list re-enqueues after each dequeue. Obstacles and waypoints never reach
/// the processor and cannot reorder the other lists, so they are left out.
pub fn feed_order(lists: &[(Vec<f32>, Vec<RowItem>)]) -> Vec<RowItem> {
    struct Node<'a> {
        beats: &'a [f32],
        items: &'a [RowItem],
        idx: usize,
        ins: u64,
    }
    let mut nodes: Vec<Node> = Vec::new();
    for (k, (beats, items)) in lists.iter().enumerate() {
        if !items.is_empty() {
            nodes.push(Node { beats, items, idx: 0, ins: k as u64 });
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

#[cfg(test)]
mod tests {
    use super::*;

    fn note(time: f32, line: i32, layer: i32, color: ColorType, dir: i32) -> RowNote {
        RowNote::new(time, line, layer, color, dir, 0.0, false)
    }

    fn run(notes: &mut [RowNote], sliders: &mut [RowSlider]) {
        let mut order: Vec<(f32, RowItem)> = (0..notes.len()).map(|i| (notes[i].time, RowItem::Note(i as u32))).collect();
        order.extend((0..sliders.len()).map(|i| (sliders[i].time, RowItem::Slider(i as u32))));
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let order: Vec<RowItem> = order.into_iter().map(|o| o.1).collect();
        process(notes, sliders, &order);
    }

    #[test]
    fn stacked_column_layers() {
        let mut notes = vec![
            note(1.0, 1, 2, ColorType::A, 1),
            note(1.0, 1, 0, ColorType::A, 1),
            RowNote::new(1.0, 2, 1, ColorType::None, 9, 0.0, true),
        ];
        run(&mut notes, &mut []);
        assert_eq!(notes.iter().map(|n| n.before_jump_layer).collect::<Vec<_>>(), vec![1, 0, 0]);
    }

    #[test]
    fn same_colour_snap() {
        // 45° off the down direction, beyond the 40° alignment limit: no snap
        let mut notes = vec![note(1.0, 1, 0, ColorType::A, 1), note(1.0, 2, 1, ColorType::A, 1)];
        run(&mut notes, &mut []);
        assert_eq!(notes[0].angle_offset, 0.0);
        // two dots always snap to the line
        let mut notes = vec![note(1.0, 1, 0, ColorType::A, 8), note(1.0, 2, 1, ColorType::A, 8)];
        run(&mut notes, &mut []);
        assert!((notes[0].angle_offset + 45.0).abs() < 1e-3, "{}", notes[0].angle_offset);
        assert_eq!(notes[0].angle_offset, notes[1].angle_offset);
        let mut notes = vec![note(1.0, 1, 0, ColorType::B, 1), note(1.0, 1, 1, ColorType::B, 8)];
        run(&mut notes, &mut []);
        assert_eq!((notes[0].angle_offset, notes[1].angle_offset), (0.0, 0.0));
    }

    #[test]
    fn rabbit_jump_flip() {
        // red right of blue: both flip
        let mut notes = vec![note(1.0, 2, 0, ColorType::A, 1), note(1.0, 1, 0, ColorType::B, 1), note(2.0, 0, 0, ColorType::A, 1)];
        run(&mut notes, &mut []);
        assert_eq!(notes[0].flip_line_index, 1);
        assert_eq!(notes[0].flip_y_side, 1.0);
        assert_eq!(notes[1].flip_line_index, 2);
        assert_eq!(notes[1].flip_y_side, -1.0);
        // an arc in the row stops the flip
        let mut notes = vec![note(1.0, 2, 0, ColorType::A, 1), note(1.0, 1, 0, ColorType::B, 1), note(2.0, 0, 0, ColorType::A, 1)];
        let mut sliders = vec![RowSlider::new(false, 1.0, 1.5, (2, 0), (2, 0))];
        run(&mut notes, &mut sliders);
        assert_eq!(notes[0].flip_line_index, 2);
        assert!(sliders[0].has_head_note);
        assert_eq!(notes[0].scoring, ScoringType::ArcHead);
    }

    #[test]
    fn chain_head_and_arc_tail() {
        let mut notes = vec![note(1.0, 1, 0, ColorType::A, 1), note(2.0, 1, 2, ColorType::A, 0)];
        let mut sliders = vec![RowSlider::new(true, 1.0, 1.25, (1, 0), (1, 1)), RowSlider::new(false, 1.0, 2.0, (1, 0), (1, 2))];
        run(&mut notes, &mut sliders);
        assert_eq!(notes[0].gameplay, GameplayType::BurstSliderHead);
        assert_eq!(notes[0].scoring, ScoringType::ChainHeadArcHead);
        assert_eq!(notes[1].scoring, ScoringType::ArcTail);
        assert!(sliders[1].has_tail_note && sliders[1].has_head_note);
        assert_eq!(sliders[1].tail_note, Some(1));
    }

    #[test]
    fn enumerator_ties_round_robin() {
        // A re-enqueues behind B after its first dequeue
        let lists = vec![
            (vec![0.0, 0.0], vec![RowItem::Note(0), RowItem::Note(1)]),
            (vec![0.0], vec![RowItem::Slider(0)]),
        ];
        assert_eq!(feed_order(&lists), vec![RowItem::Note(0), RowItem::Slider(0), RowItem::Note(1)]);
    }

    #[test]
    fn time_to_prev_color_note() {
        // the first slice's previous time is -1; a note 0.5 ms into a slice belongs to it; bombs get 0
        let mut notes = vec![
            note(2.0, 1, 0, ColorType::A, 1),
            note(2.0005, 2, 0, ColorType::B, 1),
            RowNote::new(2.1, 1, 1, ColorType::None, 9, 0.0, true),
            note(2.1, 1, 0, ColorType::A, 1),
            note(2.1015, 2, 0, ColorType::B, 1),
        ];
        run(&mut notes, &mut []);
        let t: Vec<f32> = notes.iter().map(|n| n.time_to_prev_color_note).collect();
        assert_eq!(t[0], 3.0);
        assert_eq!(t[1], st(d(2.0005f32) + 1.0));
        assert_eq!(t[2], 0.0);
        assert_eq!(t[3], st(d(2.1f32) - 2.0));
        assert_eq!(t[4], st(d(2.1015f32) - d(2.1f32)));
    }
}
