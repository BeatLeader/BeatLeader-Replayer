use super::grid::grid_dts;
use super::*;

#[test]
fn rotation_is_look_rotation_rolled() {
    let m = sparkles_rotation(Vec3::new(0.0, 0.0, 2.0), Vec3::Y);
    let (s, c) = 40f32.to_radians().sin_cos();
    for (a, b) in m[0].iter().zip([c, s, 0.0]) {
        assert!((a - b).abs() < 1e-6);
    }
    for (a, b) in m[1].iter().zip([-s, c, 0.0]) {
        assert!((a - b).abs() < 1e-6);
    }
    assert_eq!(m[2], [0.0, 0.0, 1.0]);
}

#[test]
fn color32_rounds_half_to_even() {
    assert_eq!(color32([1.0, 0.0, 2.0, 0.5]), [255, 0, 255, 128]);
    assert_eq!(color32([0.5 / 255.0, 1.5 / 255.0, -1.0, 0.0]), [0, 2, 0, 0]);
}

#[test]
fn grid_dts_fall_back_to_the_song_time() {
    let times = [0.0, 0.5, 1.0, 1.0, 2.0];
    let dts = [f32::NAN, 0.25, f32::NAN, f32::NAN, f32::NAN];
    let tl = Timeline {
        times: &times,
        dts: Some(&dts),
        freezes: &[],
        run_clock: true,
    };
    // Time.deltaTime stops at maximumDeltaTime
    assert_eq!(grid_dts(&tl, 2.0), vec![0.0, 0.25, 0.25, 0.0, 0.3]);
}

#[test]
fn repeated_frames_follow_theirs_and_take_the_next_delivery() {
    let times = [0.0, 0.5, 1.0];
    let dts = [0.1, 0.2, 0.3];
    let tl = Timeline {
        times: &times,
        dts: Some(&dts),
        freezes: &[],
        run_clock: true,
    };
    let grid = Grid::new(&tl, &[(1, 0.05), (1, 0.06)], 1.0);
    assert_eq!(grid.times, vec![0.0, 0.5, 0.5, 0.5, 1.0]);
    assert_eq!(grid.dts, vec![0.1, 0.2, 0.05, 0.06, 0.3]);
    assert_eq!(grid.of_frame, vec![0, 1, 4]);
    // seen at 0.5 (frame 1): the replayer's Tick in the first repeated frame
    assert_eq!(emit_frame(&tl, &grid, 1.0, 0.5), (2, false));
    assert_eq!(emit_frame(&tl, &grid, 0.5, 0.0), (1, false));
    assert_eq!(emit_frame(&tl, &grid, 2.0, 2.0), (5, false));
}
