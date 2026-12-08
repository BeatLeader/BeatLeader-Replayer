use super::super::clock::{BoostTimeline, Clock};
use super::*;

fn ev(t: f32, value: i32) -> ChromaEv {
    ChromaEv {
        t,
        value,
        float_value: 1.0,
        ord: 0,
        color: None,
        gradient: None,
        ids: None,
        prop_ids: None,
        easing: None,
        hsv: false,
    }
}

fn palette() -> Palette {
    let red = [1.0, 0.0, 0.0, 1.0];
    let blue = [0.0, 0.0, 1.0, 1.0];
    let m = [1.0, 1.0, 1.0, 0.75];
    Palette {
        orig: [red, blue, red, blue],
        mult: [m; 4],
        hmult: [[1.0; 4]; 4],
        light: [mul(red, m), mul(blue, m), mul(red, m), mul(blue, m)],
        w: [1.0; 4],
        w_boost: [1.0; 4],
    }
}

#[test]
fn colors_ids_and_gradients() {
    let sw = serde_json::json!({"lightsId": 1, "offColorIntensity": 0.0});
    let mut a = ev(1.0, 1);
    a.color = Some([0.0, 1.0, 0.0, 1.0]);
    a.ids = Some(vec![2]);
    let mut b = ev(2.0, 5);
    b.ids = Some(vec![1]);
    let mut g = ev(3.0, 1);
    g.gradient = Some(Gradient {
        start_time: 3.0,
        duration: 2.0,
        start: [1.0, 1.0, 1.0, 1.0],
        end: [0.0, 0.0, 0.0, 1.0],
        easing: Easing::Linear,
    });
    let clock = Clock::default();
    let boost = BoostTimeline::default();
    let units = [(None, Some(0i64)), (None, Some(1))];
    let s = ChromaSwitch::new(&sw, palette(), vec![a, b, g], &boost, &clock, &units, None);
    let g1 = s.groups.iter().find(|g| g.units.contains(&1)).unwrap();
    let g0 = s.groups.iter().find(|g| g.units.contains(&0)).unwrap();
    assert_eq!(
        s.group_color(g0, 0.5, &boost, &clock).color,
        [1.0, 0.0, 0.0, 0.0]
    );
    let c = s.group_color(g1, 2.5, &boost, &clock).color;
    assert_eq!(c, [0.0, 0.0, 1.0, 0.75]);
    let c = s.group_color(g0, 4.0, &boost, &clock).color;
    assert!(
        (c[0] - 0.5).abs() < 1e-5 && (c[3] - 0.75).abs() < 1e-6,
        "{c:?}"
    );
}

#[test]
fn color_event_at_a_gradient_end_cuts_it() {
    let sw = serde_json::json!({"lightsId": 1, "offColorIntensity": 0.0});
    let mut g = ev(0.0, 1);
    g.gradient = Some(Gradient {
        start_time: 0.0,
        duration: 2.0,
        start: [1.0, 1.0, 1.0, 1.0],
        end: [0.0, 0.0, 0.0, 0.0],
        easing: Easing::Linear,
    });
    let mut c = ev(2.0, 1);
    c.color = Some([0.0, 1.0, 0.0, 1.0]);
    c.ids = Some(vec![1]);
    let clock = Clock::new(vec![0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0]);
    let boost = BoostTimeline::default();
    let units = [(None, Some(0i64)), (None, Some(1))];
    let s = ChromaSwitch::new(&sw, palette(), vec![g, c], &boost, &clock, &units, None);
    let g0 = s.groups.iter().find(|g| g.units.contains(&0)).unwrap();
    let col = s.group_color(g0, 2.6, &boost, &clock).color;
    assert!(
        (col[0] - 0.25).abs() < 1e-5
            && (col[1] - 0.25).abs() < 1e-5
            && (col[3] - 0.25 * 0.75).abs() < 1e-5,
        "{col:?}"
    );
}
