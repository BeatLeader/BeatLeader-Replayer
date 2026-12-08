use super::parse::{static_point, Elem, Push};
use super::*;
use serde::de::{SeqAccess, Visitor};
use serde_json::json;
use serde_json::Value;
use std::fmt;

fn parse(v: Value, ty: PointType) -> Option<PointDef> {
    PointDef::parse(&v.to_string(), ty, &mut Providers::default())
}

#[test]
fn static_point_fast_path() {
    fn elems(text: &str) -> Vec<Elem<'_>> {
        struct V<'s, 'a>(&'s mut Vec<Elem<'a>>);
        impl<'de> Visitor<'de> for V<'_, 'de> {
            type Value = ();
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
                while seq.next_element_seed(Push(&mut *self.0))?.is_some() {}
                Ok(())
            }
        }
        let mut out = Vec::new();
        serde_json::Deserializer::from_str(text)
            .deserialize_seq(V(&mut out))
            .unwrap();
        out
    }
    let point = |v: Value, ty: PointType| static_point(&elems(&v.to_string()), ty);
    let p = point(
        json!([
            1,
            "splineCatmullRom",
            2,
            true,
            "easeInQuad",
            "easeOutQuad",
            0.5
        ]),
        PointType::Vec3,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        (p.src.clone(), p.time, p.easing, p.smooth, p.hsv),
        (
            Src::Static([1.0, 2.0, 1.0, 0.0]),
            0.5,
            Easing::InQuad,
            true,
            false
        )
    );
    let list = json!([
        1,
        "splineCatmullRom",
        2,
        true,
        "easeInQuad",
        "easeOutQuad",
        0.5
    ]);
    let general = general_point(
        list.as_array().unwrap(),
        PointType::Vec3,
        &mut Providers::default(),
    )
    .unwrap();
    assert_eq!(general, (p.clone(), false));
    assert_eq!(parse(json!([list]), PointType::Vec3).unwrap().points[0], p);
    assert_eq!(
        parse(json!([1, 2, 3]), PointType::Vec3)
            .unwrap()
            .point_time(0),
        0.0
    );
    assert!(parse(json!([[0, 0, 0, 0], 5]), PointType::Vec3).is_none());
    assert!(parse(json!([]), PointType::Float).is_none());
    assert!(parse(json!({"a": 1}), PointType::Float).is_none());
    assert_eq!(
        point(json!(["baseHeadPosition", 0]), PointType::Vec3),
        Some(None)
    );
    assert_eq!(
        point(json!([1, 2, 3, 0, [1, 1, 1, "opAdd"]]), PointType::Vec3),
        Some(None)
    );
    assert_eq!(point(json!([1, 2, 0]), PointType::Vec3), Some(None));
    assert_eq!(point(json!([1, 2, 3, 4, 0]), PointType::Vec3), Some(None));
    assert_eq!(
        point(json!([1, 2, 3, 0, "easeNope"]), PointType::Vec3),
        None
    );
}

#[test]
fn null_reads_as_zero() {
    let pf = ProviderFrame::default();
    let d = parse(json!([[null, -28, 69, 0]]), PointType::Vec3).unwrap();
    assert_eq!(
        (d.count(), d.at(0.5, &pf)),
        (1, PValue::V3(Vec3::new(0.0, -28.0, 69.0)))
    );
    assert_eq!(
        parse(json!([[3, null]]), PointType::Float)
            .unwrap()
            .point_time(0),
        0.0
    );
    assert_eq!(
        parse(json!([null, 5, 1]), PointType::Vec3)
            .unwrap()
            .at(0.0, &pf)
            .v3(),
        Vec3::new(0.0, 5.0, 1.0)
    );
    let d = parse(
        json!([[1, null, 3, 0, [null, 2, 1, "opAdd"]]]),
        PointType::Vec3,
    )
    .unwrap();
    assert_eq!(d.at(0.0, &pf).v3(), Vec3::new(1.0, 2.0, 4.0));
    assert!(parse(json!([[1, {"a": 1}, 3, 0]]), PointType::Vec3).is_none());
    assert!(parse(json!([[0, 0], null]), PointType::Float).is_none());
}

#[test]
fn flat_list_and_points() {
    let pf = ProviderFrame::default();
    let d = parse(json!([1, 2, 3]), PointType::Vec3).unwrap();
    assert_eq!(d.count(), 1);
    assert_eq!(d.at(0.7, &pf), PValue::V3(Vec3::new(1.0, 2.0, 3.0)));
    let d = parse(
        json!([[0, 0, 0, 0], [10, 0, 0, 0.5, "easeInQuad"], [10, 20, 0, 1]]),
        PointType::Vec3,
    )
    .unwrap();
    assert_eq!(d.at(-1.0, &pf).v3(), Vec3::ZERO);
    assert_eq!(d.at(0.25, &pf).v3(), Vec3::new(2.5, 0.0, 0.0));
    assert_eq!(d.at(0.75, &pf).v3(), Vec3::new(10.0, 10.0, 0.0));
    assert_eq!(d.at(2.0, &pf).v3(), Vec3::new(10.0, 20.0, 0.0));
    assert!(d.interpolate(1.0, &pf).1);
    let d = parse(json!([[0, "easeOutQuad", 5], [1, 1]]), PointType::Float).unwrap();
    assert_eq!(d.point_time(0), 5.0);
    assert!(parse(json!([[0, 0, 0]]), PointType::Vec3).is_none());
    assert!(parse(json!([[0, 0, 0, 0, "easeWobble"]]), PointType::Vec3).is_none());
    assert!(parse(json!([["baseNothing", 0]]), PointType::Float).is_none());
}

#[test]
fn catmull_rom_and_hsv() {
    let pf = ProviderFrame::default();
    let d = parse(
        json!([
            [0, 0, 0, 0],
            [1, 1, 0, 0.5, "splineCatmullRom"],
            [2, 0, 0, 1, "splineCatmullRom"]
        ]),
        PointType::Vec3,
    )
    .unwrap();
    assert!((d.at(0.5, &pf).v3() - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-6);
    let v = d.at(0.25, &pf).v3();
    let (t, tt, ttt) = (0.5f32, 0.25f32, 0.125f32);
    let q0 = -ttt + 2.0 * tt - t;
    let q1 = 3.0 * ttt - 5.0 * tt + 2.0;
    let q2 = -3.0 * ttt + 4.0 * tt + t;
    let q3 = ttt - tt;
    let want = 0.5
        * (Vec3::ZERO * q0
            + Vec3::ZERO * q1
            + Vec3::new(1.0, 1.0, 0.0) * q2
            + Vec3::new(2.0, 0.0, 0.0) * q3);
    assert!((v - want).length() < 1e-6, "{v} {want}");
    let d = parse(
        json!([[1, 0, 0, 1, 0], [0, 0, 1, 0, 1, "lerpHSV"]]),
        PointType::Vec4,
    )
    .unwrap();
    let c = d.at(0.5, &pf).v4();
    let h = rgb_to_hsv(c.x, c.y, c.z);
    assert!((h[0] - 1.0 / 3.0).abs() < 1e-5, "{c} {h:?}");
    assert!((c.w - 0.5).abs() < 1e-6);
}

#[test]
fn quaternions_and_modifiers() {
    let pf = ProviderFrame::default();
    let d = parse(json!([[0, 0, 0, 0], [0, 90, 0, 1]]), PointType::Quat).unwrap();
    let q = d.at(0.5, &pf).q();
    assert!(q.dot(euler_deg(0.0, 45.0, 0.0)).abs() > 0.999_999);
    let d = parse(
        json!([[1, 2, 3, 0, [1, 1, 1, "opAdd"], [2, 2, 2, "opMul"]]]),
        PointType::Vec3,
    )
    .unwrap();
    assert_eq!(d.at(0.0, &pf).v3(), Vec3::new(4.0, 6.0, 8.0));
    let d = parse(json!([[0, 45, 0, 0, [0, 45, 0, "opAdd"]]]), PointType::Quat).unwrap();
    assert!(d.at(0.0, &pf).q().dot(euler_deg(0.0, 90.0, 0.0)).abs() > 0.999_999);
    assert!(parse(json!([[1, 0, [1, "opAdd", "opMul"]]]), PointType::Float).is_none());
}

#[test]
fn providers_feed_points() {
    let mut providers = Providers::default();
    let d = PointDef::parse(
        &json!([["baseHeadPosition.xz", 7, 0]]).to_string(),
        PointType::Vec3,
        &mut providers,
    )
    .unwrap();
    assert!(d.dynamic);
    let pf = ProviderFrame {
        time: 0.0,
        values: vec![[1.5, -2.0, 0.0, 0.0]],
    };
    assert_eq!(d.at(0.0, &pf).v3(), Vec3::new(1.5, -2.0, 7.0));
}

#[test]
fn slerp_extrapolates_and_takes_the_short_way() {
    let a = Quat::IDENTITY;
    let b = euler_deg(0.0, 90.0, 0.0);
    assert!(
        slerp_unclamped(a, b, 2.0)
            .dot(euler_deg(0.0, 180.0, 0.0))
            .abs()
            > 0.999_99
    );
    assert!(
        slerp_unclamped(a, -b, 0.5)
            .dot(euler_deg(0.0, 45.0, 0.0))
            .abs()
            > 0.999_999
    );
    assert_eq!(hsv_to_rgb(0.0, 0.0, 0.5), [0.5, 0.5, 0.5]);
    assert_eq!(hsv_to_rgb(7.5, 1.0, 1.0), [0.0, 0.0, 0.0]);
}
