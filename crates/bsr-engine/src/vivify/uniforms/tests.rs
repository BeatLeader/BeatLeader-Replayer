use super::arena::merged_ranges;
use super::*;

/// 0.5 -> 0.214: Unity's GammaToLinearSpace.
#[test]
fn sheet_values_gamma_and_hdr() {
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
    assert!(near(
        sheet_value(3, 32, [0.5, 0.0, 1.0, 0.0]),
        [0.214041, 0.0, 1.0, 0.0]
    ));
    assert!(near(
        sheet_value(2, 32, [1.0, 0.0, 0.0, 0.0]),
        [1.0, 0.0, 0.0, 0.0]
    ));
    assert!(near(
        sheet_value(3, 0, [0.5, 0.0, 1.0, 0.0]),
        [0.5, 0.0, 1.0, 0.0]
    ));
    assert!(near(
        sheet_value(1, 32, [0.5, 2.0, 0.02, 0.5]),
        [0.214041, 4.594794, 0.001548, 0.5]
    ));
    assert!(near(
        sheet_value(1, 0, [0.5, 2.0, 0.02, 0.5]),
        [0.5, 2.0, 0.02, 0.5]
    ));
    assert!(near(
        sheet_value(0, 0, [0.5, 0.5, 0.5, 0.5]),
        [0.214041, 0.214041, 0.214041, 0.5]
    ));
    assert!(near(
        sheet_value(0, 16, [1.5, 0.5, 0.5, 0.5]),
        [1.5, 0.5, 0.5, 0.5]
    ));
    assert!(near(
        sheet_value(4, 32, [0.5, 0.5, 0.5, 0.5]),
        [0.5, 0.5, 0.5, 0.5]
    ));
}

#[test]
fn arena_upload_ranges() {
    let mut d = vec![
        (4096, 4352),
        (0, 256),
        (300_000, 300_256),
        (256, 512),
        (20_000, 20_256),
    ];
    assert_eq!(
        merged_ranges(&mut d, 16 << 10),
        vec![(0, 20_256), (300_000, 300_256)]
    );
    let mut d = vec![(0, 256), (0, 256)];
    assert_eq!(merged_ranges(&mut d, 0), vec![(0, 256)]);
    assert!(merged_ranges(&mut [], 16).is_empty());
}

#[test]
fn bloom_fog_globals() {
    let fog = BloomFogValues {
        attenuation: 0.002,
        offset: 1.5,
        height_fog_start_y: -50.0,
        height_fog_height: 25.0,
        texture_to_screen_ratio: [0.4786, 0.2692],
    };
    let value = |name: &str| match ValueSource::vector(name) {
        Some(ValueSource::BloomFog(g)) => fog.uniform(g),
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(value("_CustomFogAttenuation"), [0.002; 4]);
    assert_eq!(value("_CustomFogOffset"), [1.5; 4]);
    assert_eq!(value("_CustomFogHeightFogStartY"), [-50.0; 4]);
    assert_eq!(value("_CustomFogHeightFogHeight"), [25.0; 4]);
    assert_eq!(
        value("_CustomFogTextureToScreenRatio"),
        [0.4786, 0.2692, 0.0, 0.0]
    );
    assert_eq!(value("_StereoCameraEyeOffset"), [0.0; 4]);
    assert_eq!(ValueSource::vector("_CustomFogColor"), None);
}
