use super::{RowItem, RowNote, RowSlider, CUT_NONE, TIME_ROW_EPSILON};
use crate::unity_math::d;
use bsr_format::beatmap::ColorType;

/// Noodle's per-note results of ProcessNotesNoodleDataInTimeRow (the NE_* internal customData).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoodleRowNote {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub flip: [Option<f32>; 2],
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
pub(super) fn approx(a: f32, b: f32) -> bool {
    (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(f32::MIN_POSITIVE * 8.0)
}

/// ProcessNotesNoodleDataInTimeRow over the rows of `order`
pub(crate) fn process_noodle(
    notes: &mut [RowNote],
    sliders: &mut [RowSlider],
    ne_notes: &mut [NoodleRowNote],
    ne_sliders: &mut [NoodleRowSlider],
    order: &[RowItem],
) {
    const OFFSET: f32 = 2.0;
    let nx =
        |ne: &NoodleRowNote, n: &RowNote| ne.x.map(|x| x + OFFSET).unwrap_or(n.line_index as f32);
    let ny = |ne: &NoodleRowNote, n: &RowNote| ne.y.unwrap_or(n.layer as f32);
    let head_xy = |sl: &RowSlider, ne: &NoodleRowSlider| {
        (
            ne.x.map(|x| x + OFFSET).unwrap_or(sl.head_line as f32),
            ne.y.unwrap_or(sl.head_layer as f32),
        )
    };
    let tail_xy = |sl: &RowSlider, ne: &NoodleRowSlider| {
        (
            ne.tail_x.map(|x| x + OFFSET).unwrap_or(sl.tail_line as f32),
            ne.tail_y.unwrap_or(sl.tail_layer as f32),
        )
    };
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
        let row_notes: Vec<u32> = items
            .iter()
            .filter_map(|i| {
                if let RowItem::Note(n) = i {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        let row_sliders: Vec<u32> = items
            .iter()
            .filter_map(|i| {
                if let RowItem::Slider(s) = i {
                    Some(*s)
                } else {
                    None
                }
            })
            .collect();
        // ProcessColorNotesInTimeRowPatch: exactly two color notes, different colours crossing
        let color: Vec<u32> = row_notes
            .iter()
            .copied()
            .filter(|&n| {
                notes[n as usize].color != ColorType::None
                    && notes[n as usize].cut_direction != CUT_NONE
            })
            .collect();
        if color.len() == 2 {
            let (a, b) = (color[0] as usize, color[1] as usize);
            let li = [nx(&ne_notes[a], &notes[a]), nx(&ne_notes[b], &notes[b])];
            let ll = [ny(&ne_notes[a], &notes[a]), ny(&ne_notes[b], &notes[b])];
            let (ca, cb) = (notes[a].color, notes[b].color);
            if ca != cb
                && ((ca == ColorType::A && li[0] > li[1]) || (ca == ColorType::B && li[0] < li[1]))
            {
                for (i, &n) in [a, b].iter().enumerate() {
                    ne_notes[n].flip_line_index = li[1 - i];
                    let mut side = if li[i] > li[1 - i] { 1.0 } else { -1.0 };
                    if (li[i] > li[1 - i] && ll[i] < ll[1 - i])
                        || (li[i] < li[1 - i] && ll[i] > ll[1 - i])
                    {
                        side *= -1.0;
                    }
                    ne_notes[n].flip_y_side = side;
                    set_flip[n] = true;
                }
            }
        }
        let mut columns: Vec<(f32, Vec<u32>)> = Vec::new();
        for &n in &row_notes {
            let (x, y) = (
                nx(&ne_notes[n as usize], &notes[n as usize]),
                ny(&ne_notes[n as usize], &notes[n as usize]),
            );
            let ci = match columns.iter().position(|c| c.0 == x) {
                Some(i) => i,
                None => {
                    columns.push((x, Vec::new()));
                    columns.len() - 1
                }
            };
            let col = &mut columns[ci].1;
            let at = col
                .iter()
                .position(|&m| ny(&ne_notes[m as usize], &notes[m as usize]) > y);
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
        for &s in &row_sliders {
            let (hx, hy) = head_xy(&sliders[s as usize], &ne_sliders[s as usize]);
            for &n in &row_notes {
                let (x, y) = (
                    nx(&ne_notes[n as usize], &notes[n as usize]),
                    ny(&ne_notes[n as usize], &notes[n as usize]),
                );
                if !approx(hx, x) || !approx(hy, y) {
                    continue;
                }
                sliders[s as usize].has_head_note = true;
                if sliders[s as usize].head_note.is_none() {
                    sliders[s as usize].head_note = Some(n);
                }
                ne_sliders[s as usize].start_layer = ne_notes[n as usize].start_layer;
                if sliders[s as usize].burst {
                    notes[n as usize].change_to_burst_slider_head();
                } else {
                    // mod omission not ported: NE's replacement drops the arc head's angle offset
                    sliders[s as usize].head_angle_offset =
                        notes[n as usize].angle_offset_for_slider();
                    notes[n as usize].mark_as_slider_head();
                }
            }
        }
        let tails_in_row: Vec<u32> = (0..sliders.len() as u32)
            .filter(|&t| (d(sliders[t as usize].tail_time) - d(*row_t)).abs() < d(TIME_ROW_EPSILON))
            .collect();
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
        for &t in &tails_in_row {
            let (tx, ty) = tail_xy(&sliders[t as usize], &ne_sliders[t as usize]);
            for &n in &row_notes {
                let (x, y) = (
                    nx(&ne_notes[n as usize], &notes[n as usize]),
                    ny(&ne_notes[n as usize], &notes[n as usize]),
                );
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
