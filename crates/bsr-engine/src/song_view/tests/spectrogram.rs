use super::*;

/// Along the strip's middle near song time t: (offset in pixels from t's own place, value).
fn brightest(px: &[[u8; 4]], layout: &SongLayout, t: f32, reach: f32) -> (f32, u8) {
    let middle = layout.position(0.0, 0.0, t).unwrap();
    let a = pixel(middle);
    let (mut best, mut best_v) = (0.0, 0u8);
    for k in -200..=200 {
        let tk = t + reach * k as f32 / 200.0;
        let Some(p) = layout.position(0.0, 0.0, tk) else {
            continue;
        };
        let p = pixel(p);
        if p.0 < 0.0 || p.1 < 0.0 || p.0 >= SIZE as f32 || p.1 >= SIZE as f32 {
            continue;
        }
        let v = px[(p.1 as u32 * SIZE + p.0 as u32) as usize][1];
        if v > best_v {
            best_v = v;
            let d = ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
            best = if k < 0 { -d } else { d };
        }
    }
    (best, best_v)
}

#[test]
fn spectrogram_rows_stand_at_their_time() {
    let (bins, rate) = (4u32, 20.0f32);
    for layout in [track(), game()] {
        for style in [SpectrogramStyle::Flat, SpectrogramStyle::Relief] {
            for peak in [30u32, 37, 41] {
                let mut data = vec![0u8; (bins * 80) as usize];
                data[(peak * bins) as usize..((peak + 1) * bins) as usize].fill(255);
                let mut view = SongView::default();
                view.set_spectrogram(Some(Spectrogram { bins, rate, data }));
                let mut f = frame(&layout, [false; LAYERS]);
                f.spectrogram = Some(style);
                // the height field seen from above: no height
                f.spectrogram_height = 0.0;
                view.set_frame(Some(f));
                let Some(px) = draw(&mut view) else {
                    eprintln!("no adapter: skipped");
                    return;
                };
                let t = peak as f32 / rate;
                let (off, v) = brightest(&px, &layout, t, 0.2);
                // one lit frame: a pixel centre within half a pixel of it
                assert!(v > 150, "{style:?} frame {peak}: peak {v}");
                assert!(
                    off.abs() <= 1.5,
                    "{style:?} frame {peak}: brightest {off:.2} px from its time"
                );
            }
        }
    }
}

#[test]
fn coarse_spectrogram_stays_at_its_time() {
    let (bins, rate) = (4u32, 300.0f32);
    // metres a second: 2 (15 frames a pixel: level 1), 0.5 (59: level 2)
    for (speed, limit) in [(2.0f32, 8192), (0.5, 8192), (2.0, 64)] {
        let layout = SongLayout {
            knots: vec![
                Knot {
                    time: 0.0,
                    z: 0.0,
                    yaw: 0.0,
                },
                Knot {
                    time: 20.0 / speed,
                    z: 20.0,
                    yaw: 0.0,
                },
            ],
        };
        let frames = (20.0 / speed * rate) as u32;
        // a second lit around t = 5 s
        let (a, b) = ((4.5 * rate) as u32, (5.5 * rate) as u32);
        let mut data = vec![0u8; (bins * frames) as usize];
        data[(a * bins) as usize..(b * bins) as usize].fill(255);
        let mut view = SongView::default();
        view.set_texture_limit(limit);
        view.set_spectrogram(Some(Spectrogram { bins, rate, data }));
        let mut f = frame(&layout, [false; LAYERS]);
        f.spectrogram = Some(SpectrogramStyle::Flat);
        view.set_frame(Some(f));
        let Some(px) = draw(&mut view) else {
            eprintln!("no adapter: skipped");
            return;
        };
        // the lit stretch's middle row: half its pixels each side
        let column = SIZE / 2;
        let rows: Vec<f32> = (0..SIZE)
            .filter(|r| px[(r * SIZE + column) as usize][1] > 128)
            .map(|r| r as f32 + 0.5)
            .collect();
        assert!(!rows.is_empty(), "{speed} m/s, limit {limit}: nothing lit");
        let mid = (rows[0] + rows[rows.len() - 1]) * 0.5;
        let want = pixel(
            layout
                .position(0.0, 0.0, (a + b) as f32 * 0.5 / rate)
                .unwrap(),
        )
        .1;
        let len = rows[rows.len() - 1] - rows[0] + 1.0;
        let want_len = speed * PX_PER_M;
        assert!(
            (mid - want).abs() <= 1.5 && (len - want_len).abs() <= 3.0,
            "{speed} m/s, limit {limit}: lit {len} px around {mid}, want {want_len} around {want}"
        );
    }
}

#[test]
fn tilted_strip_keeps_its_high_edge() {
    let mut view = SongView::default();
    view.set_spectrogram(Some(Spectrogram {
        bins: 2,
        rate: 10.0,
        data: vec![255; 2 * 40],
    }));
    let layout = game();
    let mut f = frame(&layout, [false; LAYERS]);
    f.spectrogram = Some(SpectrogramStyle::Flat);
    f.spectrogram_x = [-3.0, -1.0];
    f.spectrogram_tilt = 60.0;
    view.set_frame(Some(f));
    let Some(px) = draw(&mut view) else {
        eprintln!("no adapter: skipped");
        return;
    };
    let row = pixel(layout.position(0.0, 0.0, 1.6).unwrap()).1 as u32;
    let lit: Vec<u32> = (0..SIZE)
        .filter(|c| px[(row * SIZE + c) as usize][1] > 128)
        .collect();
    // top down: 2 m at 60 degrees spans 1 m across, from x -2 to -1
    let (lo, hi) = (
        pixel(Vec3::new(-2.0, 0.0, 0.0)).0,
        pixel(Vec3::new(-1.0, 0.0, 0.0)).0,
    );
    let (first, last) = (
        *lit.first().unwrap() as f32,
        *lit.last().unwrap() as f32 + 1.0,
    );
    assert!(
        (first - lo).abs() <= 1.0 && (last - hi).abs() <= 1.0,
        "lit {first}..{last}, want {lo}..{hi}"
    );
}

#[test]
fn store_levels_are_means_of_their_frames() {
    let mut s = store::Store::new(2, 100, 300.0, 64).unwrap();
    assert_eq!((s.per_row, s.merge, s.frames), (32, 1, 100));
    assert_eq!(s.levels, [[100, 13], [113, 2]]);
    assert_eq!(s.rows, (100u32 + 13 + 2).div_ceil(32));
    s.take_dirty_rows();
    let frames: Vec<u8> = (0..100u32).flat_map(|f| [f as u8, 255 - f as u8]).collect();
    s.write(0, &frames);
    let at = |index: u32, bin: u32| s.data[(index * 2 + bin) as usize];
    // frames 8..16: mean 11.5 rounds up
    assert_eq!((at(101, 0), at(101, 1)), (12, 244));
    // the last level 1 texel: frames 96..100
    assert_eq!(at(112, 0), 98);
    // level 2: frames 64..100
    assert_eq!(at(114, 0), 82);
}

#[test]
fn store_uploads_only_the_rows_written() {
    // 16 frames a row: 800 + 100 + 13 frames
    let mut s = store::Store::new(4, 800, 300.0, 64).unwrap();
    assert_eq!((s.per_row, s.merge, s.rows), (16, 1, 58));
    s.take_dirty_rows();
    s.write(320, &[7; 4 * 64]);
    // level 0's frames 320..384, level 1's 40..48 (840..848), level 2's 5 (905)
    assert_eq!(s.take_dirty_rows(), vec![20..24, 52..53, 56..57]);
    assert!(s.take_dirty_rows().is_empty());
    s.mark_all();
    assert_eq!(s.take_dirty_rows(), vec![0..58]);
}

#[test]
fn store_merges_a_song_too_long() {
    // a 64 x 64 texture of 4 bins: 1024 frames with the levels
    let mut s = store::Store::new(4, 2400, 300.0, 64).unwrap();
    assert_eq!(s.merge, 3);
    assert_eq!(s.frames, 800);
    assert!(s.frames + s.levels[0][1] + s.levels[1][1] <= 16 * 64);
    assert_eq!(s.rate, 100.0);
    // the peak of the frames merged
    let mut data = vec![0u8; 4 * 3];
    data[4] = 200;
    s.write(300, &data);
    assert_eq!(s.data[100 * 4], 200);
}
