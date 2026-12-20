use super::*;

#[test]
fn lines_stand_where_the_layout_puts_their_time() {
    for layout in [track(), game()] {
        for (t, x) in [(1.5, 0.0), (1.9, -0.5), (2.1, 1.0)] {
            let mut view = SongView::default();
            view.set_lines(
                Layer::Channels,
                vec![line(t, [x - 0.25, x + 0.25], [0.1, 3.0])],
            );
            view.set_frame(Some(frame(&layout, [false, true, false])));
            let Some(px) = draw(&mut view) else {
                eprintln!("no adapter: skipped");
                return;
            };
            let got = centre(&px).expect("the line drawn");
            let want = pixel(layout.position(x, 0.0, t).unwrap());
            assert!(
                (got.0 - want.0).abs() < 0.75 && (got.1 - want.1).abs() < 0.75,
                "t {t}: drawn at {got:?}, the layout at {want:?}"
            );
        }
    }
    // outside the window: nothing
    let mut view = SongView::default();
    view.set_lines(
        Layer::Grid,
        vec![SongLine {
            flags: SongLine::GRID,
            ..line(3.5, [0.0; 2], [0.1, 3.0])
        }],
    );
    view.set_frame(Some(frame(&track(), [true, false, false])));
    if let Some(px) = draw(&mut view) {
        assert!(centre(&px).is_none());
    }
}

#[test]
fn rails_run_along_the_window() {
    let mut view = SongView::default();
    view.set_lines(
        Layer::Rails,
        vec![SongLine {
            t0: -1e9,
            t1: 1e9,
            color: [1.0; 4],
            width: [0.1, 3.0],
            ..Default::default()
        }],
    );
    let mut f = frame(&track(), [false, false, true]);
    f.knots.iter_mut().for_each(|k| k.yaw = 0.0);
    f.fade = [1.0, 1.0];
    view.set_frame(Some(f));
    let Some(px) = draw(&mut view) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let lit: Vec<u32> = (0..SIZE)
        .filter(|row| px[(row * SIZE + SIZE / 2) as usize][0] > 200)
        .collect();
    // z 3..17 of the window 2..18 at full alpha
    let (near, far) = (
        pixel(Vec3::new(0.0, 0.0, 3.0)).1,
        pixel(Vec3::new(0.0, 0.0, 17.0)).1,
    );
    assert!(
        lit.iter().any(|&r| (r as f32 - near).abs() < 2.0)
            && lit.iter().any(|&r| (r as f32 - far).abs() < 2.0),
        "lit rows {:?}..{:?}, want {near}..{far}",
        lit.first(),
        lit.last()
    );
}

/// Summed coverage down the column through its middle.
fn covered(px: &[[u8; 4]], column: u32) -> f32 {
    (0..SIZE)
        .map(|row| linear(px[(row * SIZE + column) as usize][0]))
        .sum()
}

#[test]
fn lines_keep_their_width() {
    let layout = game();
    for samples in [1, 4] {
        for (width, want) in [
            ([0.5, 1.0], 0.5 * PX_PER_M),
            ([0.05, 3.0], 3.0),
            ([0.0, 1.5], 1.5),
        ] {
            let mut view = SongView::default();
            view.set_lines(Layer::Grid, vec![line(1.5, [-2.0, 2.0], width)]);
            view.set_frame(Some(frame(&layout, [true, false, false])));
            let Some(px) = draw_with(&mut view, samples) else {
                eprintln!("no adapter: skipped");
                return;
            };
            let got = covered(&px, SIZE / 2);
            assert!(
                (got - want).abs() < 0.25,
                "{width:?} at {samples} samples: {got} pixels, want {want}"
            );
        }
    }
}

#[test]
fn crowded_lines_fade() {
    let layout = game();
    // 15 m/s at 12.8 pixels a metre: 0.01 s is 1.9 pixels, 0.1 s 19
    for (spacing, lit) in [(0.01, false), (0.1, true), (0.0, true)] {
        let mut view = SongView::default();
        view.set_lines(
            Layer::Grid,
            vec![SongLine {
                spacing,
                ..line(1.5, [-2.0, 2.0], [0.0, 1.0])
            }],
        );
        view.set_frame(Some(frame(&layout, [true, false, false])));
        let Some(px) = draw(&mut view) else {
            eprintln!("no adapter: skipped");
            return;
        };
        let got = covered(&px, SIZE / 2);
        assert_eq!(got > 0.5, lit, "spacing {spacing}: {got}");
    }
}
