//! The mapper's spread view of light boxes on real maps: reading it and writing it back unchanged keeps every box
//! as it was, and the totals it shows are what the game computes.

use bsr_editor::gls::{preview, BoxView};
use bsr_editor::model::*;
use bsr_editor::project::Project;
use bsr_editor::spread::{reversed, Order, Pick, Shape, Shaped, Spread, SpreadPatch};
use bsr_editor::track::filter_elements;

fn zips() -> Vec<std::path::PathBuf> {
    std::env::var("BSR_EDITOR_ZIPS")
        .map(|v| {
            v.split(';')
                .filter(|s| !s.is_empty())
                .map(Into::into)
                .collect()
        })
        .unwrap_or_default()
}

/// Every field as read, the lights as the forward filter that takes them.
fn full(v: &Spread, f: &Filter, count: i32) -> SpreadPatch {
    let forward = if f.r > 0 {
        reversed(f, count)
    } else {
        Some(*f)
    };
    SpreadPatch {
        lights: forward.map(|f| Pick {
            f: f.f,
            p: f.p,
            t: f.t,
        }),
        order: Some(v.order),
        seed: Some(v.seed),
        blocks: Some(v.blocks),
        share: Some(v.share),
        pick_random: Some(v.pick_random),
        close_gaps: v.close_gaps,
        chase: Some(v.chase),
        chase_per_light: Some(v.chase_per_light),
        fan: Some(v.fan),
        fan_per_light: Some(v.fan_per_light),
        fan_first: Some(v.fan_first),
        fan_ease: Some(v.fan_ease),
        flip: v.flip,
    }
}

fn view(s: &Shape) -> BoxView<'_> {
    BoxView {
        filter: &s.f,
        beat_param: s.w,
        beat_type: s.d,
        last_event_beat: s.last,
        value_param: s.param,
        value_type: s.t,
        value_ease: s.i,
    }
}

fn last_delay(s: &Shape, count: i32) -> f64 {
    preview(&view(s), count)
        .iter()
        .map(|e| e.delay_beats as f64)
        .fold(0.0, f64::max)
}

fn last_value(s: &Shape, count: i32) -> f64 {
    preview(&view(s), count)
        .iter()
        .map(|e| e.distribution as f64)
        .fold(0.0, |a, b| if b.abs() > a.abs() { b } else { a })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * a.abs().max(b.abs()).max(1.0)
}

fn shapes(doc: &bsr_editor::doc::Difficulty) -> Vec<Shape> {
    let mut out: Vec<Shape> = Vec::new();
    out.extend(
        doc.light_colors
            .iter()
            .flat_map(|g| g.e.iter().map(Shaped::shape)),
    );
    out.extend(
        doc.light_rotations
            .iter()
            .flat_map(|g| g.e.iter().map(Shaped::shape)),
    );
    out.extend(
        doc.light_translations
            .iter()
            .flat_map(|g| g.e.iter().map(Shaped::shape)),
    );
    out.extend(doc.fx.iter().flat_map(|g| g.e.iter().map(Shaped::shape)));
    out
}

#[test]
fn spread_on_real_maps() {
    let (mut boxes, mut switched, mut fanned, mut flipped) = (0, 0, 0, 0);
    for path in zips() {
        let bytes = std::fs::read(&path).unwrap();
        let project = Project::from_zip(&bytes).unwrap();
        for slot in &project.slots {
            for s in shapes(&slot.doc) {
                for count in [4, 8, 13, 24] {
                    boxes += 1;
                    let v = Spread::of(&s, count);
                    let mut same = s.clone();
                    full(&v, &s.f, count).apply(&mut same, count);
                    assert_eq!(same, s, "{path:?} count {count}");

                    // the chase it shows is the last light's delay
                    let full_share = v.share == 1.0;
                    if full_share && v.chase_steps > 1 {
                        let total = if v.chase_per_light {
                            v.chase * (v.chase_steps - 1) as f64
                        } else {
                            v.chase
                        };
                        assert!(close(total, last_delay(&s, count)), "{s:?} count {count}");
                        let mut other = s.clone();
                        SpreadPatch {
                            chase_per_light: Some(!v.chase_per_light),
                            ..Default::default()
                        }
                        .apply(&mut other, count);
                        assert!(
                            close(last_delay(&other, count), last_delay(&s, count)),
                            "{s:?} count {count}"
                        );
                        switched += 1;
                    }

                    // so is the fan, without easing
                    let linear = !matches!(v.fan_ease, 1..=3 | 19..=30 | 100..=102);
                    if full_share && v.fan_steps > 1 && linear {
                        let total = if v.fan_per_light {
                            v.fan * (v.fan_steps - 1) as f64
                        } else {
                            v.fan
                        };
                        assert!(close(total, last_value(&s, count)), "{s:?} count {count}");
                        let mut other = s.clone();
                        SpreadPatch {
                            fan_per_light: Some(!v.fan_per_light),
                            ..Default::default()
                        }
                        .apply(&mut other, count);
                        assert!(
                            close(last_value(&other, count), last_value(&s, count)),
                            "{s:?} count {count}"
                        );
                        fanned += 1;
                    }

                    // backward and forward again keeps the lights
                    if v.order != Order::Shuffled && full_share {
                        let mut there = s.clone();
                        let other = if v.order == Order::Forward {
                            Order::Backward
                        } else {
                            Order::Forward
                        };
                        SpreadPatch {
                            order: Some(other),
                            ..Default::default()
                        }
                        .apply(&mut there, count);
                        if reversed(&s.f, count).is_some() {
                            assert_eq!(
                                filter_elements(&there.f, count),
                                filter_elements(&s.f, count),
                                "{s:?} count {count}"
                            );
                            let mut back = there.clone();
                            SpreadPatch {
                                order: Some(v.order),
                                ..Default::default()
                            }
                            .apply(&mut back, count);
                            assert_eq!(
                                filter_elements(&back.f, count),
                                filter_elements(&s.f, count)
                            );
                            flipped += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "{boxes} boxes, {switched} chase switches, {fanned} fan switches, {flipped} order flips"
    );
}
