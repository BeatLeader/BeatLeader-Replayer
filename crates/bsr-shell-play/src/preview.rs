// beatleader-website's characteristic -> icon table; its icons are GPL-3.0.
const CHARACTERISTIC_ICONS: [(&str, &str); 25] = [
    ("standard", "standard"),
    ("onesaber", "onesaber"),
    ("noarrows", "noarrows"),
    ("90degree", "90degree"),
    ("360degree", "360degree"),
    ("lightshow", "lightshow"),
    ("lawless", "lawless"),
    ("legacy", "legacy"),
    ("generated90degree", "generated90degree"),
    ("generated360degree", "generated360degree"),
    ("horizontalstandard", "horizontalstandard"),
    ("inversestandard", "inversestandard"),
    ("invertedstandard", "invertedstandard"),
    ("verticalstandard", "verticalstandard"),
    ("rhythmgamestandard", "rhythmgamestandard"),
    (
        "standard-pinkplay_controllable",
        "standard-controllable-icon",
    ),
    (
        "onesaber-pinkplay_controllable",
        "onesaber-controllable-icon",
    ),
    ("lawless-pinkplay_controllable", "lawless-controllable-icon"),
    ("rebeat_standard", "rebeatstandard"),
    ("rebeat_onesaber", "rebeatonesaber"),
    ("rebeat_noarrows", "rebeatnoarrows"),
    ("rebeat_90degree", "rebeat90degree"),
    ("rebeat_360degree", "rebeat360degree"),
    ("rebeat_lawless", "rebeatlawless"),
    ("rebeat_lightshow", "rebeatlightshow"),
];

/// The icon file's stem in web/assets/characteristics for a characteristic in any case; None draws the cube.
pub fn characteristic_icon(name: &str) -> Option<&'static str> {
    let key = name.to_lowercase();
    CHARACTERISTIC_ICONS
        .iter()
        .find(|(characteristic, _)| *characteristic == key)
        .map(|(_, file)| *file)
}
