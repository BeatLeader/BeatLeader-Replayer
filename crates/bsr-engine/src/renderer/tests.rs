use super::*;
use crate::graphics::MirrorQuality;

/// As the game's cameras render NoteDebris: the main view unless reducedDebris, the mirror at
/// High only and never under reducedDebris.
#[test]
fn ext_views_note_debris_layer() {
    let debris = |mask: u32| mask >> bsr_ext::layer::NOTE_DEBRIS & 1 == 1;
    for eye in [bsr_ext::Eye::Hmd, bsr_ext::Eye::Desktop] {
        assert!(debris(ext_camera_layers(eye, true)));
        assert!(!debris(ext_camera_layers(eye, false)));
        assert_eq!(
            ext_camera_layers(eye, true) & !(1 << bsr_ext::layer::NOTE_DEBRIS),
            ext_camera_layers(eye, false)
        );
        for (quality, reflected) in [
            (MirrorQuality::High, true),
            (MirrorQuality::Medium, false),
            (MirrorQuality::Off, false),
        ] {
            assert_eq!(
                debris(bsr_ext::layer::mirror(
                    quality.reflect_layers(),
                    ext_camera_layers(eye, true)
                )),
                reflected,
                "{quality:?}"
            );
            assert!(
                !debris(bsr_ext::layer::mirror(
                    quality.reflect_layers(),
                    ext_camera_layers(eye, false)
                )),
                "{quality:?}"
            );
            assert_eq!(quality.reflects(9), reflected);
        }
    }
}

/// The game's _CustomFogTextureToScreenRatio at fov 60, 1920 x 1080 (probe, HD pre-pass container).
#[test]
fn fog_texture_to_screen_ratio() {
    let camera = crate::camera::Camera {
        fov_y: 60.0,
        ..Default::default()
    };
    let (_, ratio) = passes::fog_projection(camera.projection(1920.0 / 1080.0));
    assert!((ratio[0] - 0.478_618_4).abs() < 1e-6 && (ratio[1] - 0.269_222_86).abs() < 1e-6);
}
