use super::*;

fn note(time: f32, line: i32, layer: i32, color: ColorType, dir: i32) -> RowNote {
    RowNote::new(time, line, layer, color, dir, 0.0, false)
}

fn run(notes: &mut [RowNote], sliders: &mut [RowSlider]) {
    let mut order: Vec<(f32, RowItem)> = (0..notes.len())
        .map(|i| (notes[i].time, RowItem::Note(i as u32)))
        .collect();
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
    assert_eq!(
        notes
            .iter()
            .map(|n| n.before_jump_layer)
            .collect::<Vec<_>>(),
        vec![1, 0, 0]
    );
}

#[test]
fn same_colour_snap() {
    let mut notes = vec![
        note(1.0, 1, 0, ColorType::A, 1),
        note(1.0, 2, 1, ColorType::A, 1),
    ];
    run(&mut notes, &mut []);
    assert_eq!(notes[0].angle_offset, 0.0);
    let mut notes = vec![
        note(1.0, 1, 0, ColorType::A, 8),
        note(1.0, 2, 1, ColorType::A, 8),
    ];
    run(&mut notes, &mut []);
    assert!(
        (notes[0].angle_offset + 45.0).abs() < 1e-3,
        "{}",
        notes[0].angle_offset
    );
    assert_eq!(notes[0].angle_offset, notes[1].angle_offset);
    let mut notes = vec![
        note(1.0, 1, 0, ColorType::B, 1),
        note(1.0, 1, 1, ColorType::B, 8),
    ];
    run(&mut notes, &mut []);
    assert_eq!((notes[0].angle_offset, notes[1].angle_offset), (0.0, 0.0));
}

#[test]
fn rabbit_jump_flip() {
    let mut notes = vec![
        note(1.0, 2, 0, ColorType::A, 1),
        note(1.0, 1, 0, ColorType::B, 1),
        note(2.0, 0, 0, ColorType::A, 1),
    ];
    run(&mut notes, &mut []);
    assert_eq!(notes[0].flip_line_index, 1);
    assert_eq!(notes[0].flip_y_side, 1.0);
    assert_eq!(notes[1].flip_line_index, 2);
    assert_eq!(notes[1].flip_y_side, -1.0);
    let mut notes = vec![
        note(1.0, 2, 0, ColorType::A, 1),
        note(1.0, 1, 0, ColorType::B, 1),
        note(2.0, 0, 0, ColorType::A, 1),
    ];
    let mut sliders = vec![RowSlider::new(false, 1.0, 1.5, (2, 0), (2, 0))];
    run(&mut notes, &mut sliders);
    assert_eq!(notes[0].flip_line_index, 2);
    assert!(sliders[0].has_head_note);
    assert_eq!(notes[0].scoring, ScoringType::ArcHead);
}

#[test]
fn chain_head_and_arc_tail() {
    let mut notes = vec![
        note(1.0, 1, 0, ColorType::A, 1),
        note(2.0, 1, 2, ColorType::A, 0),
    ];
    let mut sliders = vec![
        RowSlider::new(true, 1.0, 1.25, (1, 0), (1, 1)),
        RowSlider::new(false, 1.0, 2.0, (1, 0), (1, 2)),
    ];
    run(&mut notes, &mut sliders);
    assert_eq!(notes[0].gameplay, GameplayType::BurstSliderHead);
    assert_eq!(notes[0].scoring, ScoringType::ChainHeadArcHead);
    assert_eq!(notes[1].scoring, ScoringType::ArcTail);
    assert!(sliders[1].has_tail_note && sliders[1].has_head_note);
    assert_eq!(sliders[1].tail_note, Some(1));
}

#[test]
fn enumerator_ties_round_robin() {
    let lists = vec![
        (vec![0.0, 0.0], vec![RowItem::Note(0), RowItem::Note(1)]),
        (vec![0.0], vec![RowItem::Slider(0)]),
    ];
    assert_eq!(
        feed_order(&lists),
        vec![RowItem::Note(0), RowItem::Slider(0), RowItem::Note(1)]
    );
}

#[test]
fn time_to_prev_color_note() {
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
