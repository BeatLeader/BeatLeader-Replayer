use bsr_shell_core::settings::trails::TrailStyle;
use bsr_shell_play::custom_models::{
    md5_hex, url_name, Choice, Host, ModelError, ModelKind, ModelRef, Part,
};

use super::{lib, on, s, settings, A, B};

#[test]
fn md5_matches_rfc_1321() {
    let cases = [
        ("", "d41d8cd98f00b204e9800998ecf8427e"),
        ("a", "0cc175b9c0f1b6a831c399e269772661"),
        ("abc", "900150983cd24fb0d6963f7d28e17f72"),
        ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
        (
            "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
            "57edf4a22be3c955ac49da2e2107b67a",
        ),
    ];
    for (text, hex) in cases {
        assert_eq!(md5_hex(text.as_bytes()), hex, "{text:?}");
    }
    let sizes = [
        (55, "ef1772b6dff9a122358552954ad0df65"),
        (56, "3b0c8ac703f828b04c6c197006d17218"),
        (64, "014842d480b571495a4a0363793f7367"),
    ];
    for (n, hex) in sizes {
        assert_eq!(md5_hex(&vec![b'a'; n]), hex, "{n} bytes");
    }
}

#[test]
fn refs_and_choices() {
    assert_eq!(ModelRef::parse(""), ModelRef::None);
    assert_eq!(ModelRef::parse("  "), ModelRef::None);
    assert_eq!(ModelRef::parse(&A.to_uppercase()), lib(A));
    assert_eq!(ModelRef::parse("beatmods:8155"), ModelRef::BeatMods(8155));
    assert_eq!(
        ModelRef::parse("beatmods:x"),
        ModelRef::Url("beatmods:x".into())
    );
    assert_eq!(
        ModelRef::parse("beatmods:"),
        ModelRef::Url("beatmods:".into())
    );
    let url = "https://example.com/a.saber";
    assert_eq!(ModelRef::parse(url), ModelRef::Url(url.into()));
    let sealed = "sealed:https://example.com/sabers/1";
    assert_eq!(
        ModelRef::parse(sealed),
        ModelRef::Sealed("https://example.com/sabers/1".into())
    );
    for text in ["", A, "beatmods:12", url, "blob:https://x/1", sealed] {
        assert_eq!(ModelRef::parse(text).text(), text);
    }
    assert_eq!(Choice::parse(Part::TrailLeft, ""), Choice::Own);
    assert_eq!(
        Choice::parse(Part::TrailLeft, "game"),
        Choice::Model(ModelRef::Url("game".into()))
    );
    assert_eq!(
        Choice::parse(Part::TrailRight, "none"),
        Choice::Style(TrailStyle::None)
    );
    assert_eq!(
        Choice::parse(Part::TrailLeft, "timeDependence"),
        Choice::Style(TrailStyle::TimeDependence)
    );
    assert_eq!(Choice::Style(TrailStyle::Slim).text(), "slim");
    assert_eq!(Choice::parse(Part::TrailRight, A), Choice::Model(lib(A)));
    assert_eq!(Choice::parse(Part::Bombs, ""), Choice::Own);
    assert_eq!(Choice::parse(Part::Debris, "game"), Choice::Game);
    assert_eq!(
        Choice::parse(Part::Bombs, "none"),
        Choice::Model(ModelRef::Url("none".into()))
    );
    assert_eq!(
        Choice::parse(Part::SaberLeft, ""),
        Choice::Model(ModelRef::None)
    );
    assert_eq!(
        Choice::parse(Part::SaberLeft, "game"),
        Choice::Model(ModelRef::Url("game".into()))
    );
    for part in Part::ALL {
        assert_eq!(Part::parse(part.id()), Some(part));
        assert_eq!(part.bit(), [1, 2, 4, 8, 16, 32, 64, 128][part as usize]);
    }
    assert_eq!(
        url_name("https://example.com/models/My%20Saber.saber?x=1").as_deref(),
        Some("My Saber.saber")
    );
    assert_eq!(url_name("https://example.com/"), None);
}

#[test]
fn selection_wants_files_per_part() {
    let key =
        |kind, source: ModelRef| Some(bsr_shell_play::custom_models::FileKey { kind, source });
    let off = settings(&[("customSaberLeft", s(A))]);
    assert!(off.wanted().iter().all(Option::is_none));
    let sel = settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customSaberRight", s("")),
        ("customTrailLeft", s("")),
        ("customTrailRight", s(B)),
    ]);
    let w = sel.wanted();
    assert_eq!(w[Part::SaberLeft as usize], key(ModelKind::Saber, lib(A)));
    assert_eq!(w[Part::SaberRight as usize], None);
    assert_eq!(w[Part::TrailLeft as usize], key(ModelKind::Saber, lib(A)));
    assert_eq!(w[Part::TrailRight as usize], key(ModelKind::Saber, lib(B)));
    let sel = settings(&[
        on(ModelKind::Saber),
        ("customSaberLeft", s(A)),
        ("customTrailLeft", s("none")),
        ("customTrailRight", s("slim")),
    ]);
    assert_eq!(sel.wanted()[Part::TrailLeft as usize], None);
    assert_eq!(sel.wanted()[Part::TrailRight as usize], None);
    let notes = settings(&[
        on(ModelKind::Note),
        ("customNote", s(A)),
        ("customBomb", s("game")),
        ("customDebris", s("beatmods:7")),
    ]);
    let w = notes.wanted();
    assert_eq!(w[Part::Notes as usize], key(ModelKind::Note, lib(A)));
    assert_eq!(w[Part::Bombs as usize], None);
    assert_eq!(
        w[Part::Debris as usize],
        key(ModelKind::Note, ModelRef::BeatMods(7))
    );
    let own = settings(&[on(ModelKind::Note), ("customBomb", s(""))]);
    assert!(own.wanted().iter().all(Option::is_none));
}

#[test]
fn error_texts() {
    let k = ModelKind::Wall;
    assert_eq!(
        ModelError::Scheme.text(k, Host::Native),
        "Wall URL must use HTTP or HTTPS."
    );
    assert_eq!(
        ModelError::Download(404).text(k, Host::Browser),
        "Wall download: HTTP 404"
    );
    assert_eq!(
        ModelError::Missing.text(ModelKind::Note, Host::Browser),
        "This note is no longer in My models."
    );
    assert_eq!(
        ModelError::TooBig.text(ModelKind::Saber, Host::Native),
        "Saber file exceeds 64 MiB."
    );
    assert!(
        Host::Browser.fetches("blob")
            && !Host::Native.fetches("blob")
            && !Host::Native.fetches("ftp")
    );
    assert_eq!("note".parse(), Ok(ModelKind::Note));
}
