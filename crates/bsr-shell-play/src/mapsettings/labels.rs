const RECORDED: &str = "recorded in the replay";
const RECORDED_MODIFIERS: &str = "recorded in the replay (its modifiers)";
const JUMP: &str = "the replay's jump distance applies (Note jump: Recorded)";
const OWN_SOUNDS: &str = "the viewer's hit sounds are its own mix";
pub(super) const NO_SETTING: &str = "no viewer setting";

const NOT_APPLIED: [(&str, &str); 17] = [
    ("_playerOptions._leftHanded", RECORDED),
    ("_playerOptions._playerHeight", RECORDED),
    ("_playerOptions._automaticPlayerHeight", RECORDED),
    ("_playerOptions._noteJumpDurationTypeSettings", JUMP),
    ("_playerOptions._noteJumpFixedDuration", JUMP),
    ("_playerOptions._noteJumpStartBeatOffset", JUMP),
    ("_playerOptions._adaptiveSfx", OWN_SOUNDS),
    (
        "_playerOptions._noFailEffects",
        "no viewer setting (the MISS / X effects belong to Hit scores)",
    ),
    ("_playerOptions._advancedHud", "the viewer's HUD is its own"),
    ("_playerOptions._autoRestart", "gameplay only"),
    ("_modifiers.*", RECORDED_MODIFIERS),
    (
        "_environments._overrideEnvironments",
        "true: the viewer keeps no override environments",
    ),
    (
        "_graphics._burnMarkTrailsEnabled",
        "the viewer draws no saber burn marks",
    ),
    (
        "_chroma._useCustomEnvironment",
        "needs your own saved environments",
    ),
    (
        "_countersPlus.*",
        "Counters+ is not part of the viewer's HUD",
    ),
    ("_uiTweaks.*", "UITweaks is not part of the viewer's HUD"),
    ("_noteTweaks.*", "NoteTweaks is not part of the viewer"),
];

pub(super) const GROUP_NAMES: [(&str, &str); 9] = [
    ("_playerOptions", "Player Options"),
    ("_modifiers", "Modifiers"),
    ("_environments", "Environments"),
    ("_colors", "Colors"),
    ("_graphics", "Graphics"),
    ("_chroma", "Chroma"),
    ("_countersPlus", "Counters+"),
    ("_uiTweaks", "UITweaks"),
    ("_noteTweaks", "NoteTweaks"),
];

pub(super) const FIELD_NAMES: [(&str, &str); 30] = [
    ("_leftHanded", "Left Handed Mode"),
    ("_playerHeight", "Player Height"),
    ("_automaticPlayerHeight", "Automatic Player Height"),
    ("_sfxVolume", "SFX Volume"),
    ("_noFailEffects", "No Fail Effects"),
    ("_advancedHud", "Advanced HUD"),
    ("_autoRestart", "Auto Restart on Fail"),
    ("_noteJumpDurationTypeSettings", "Jump Duration Type"),
    ("_noteJumpFixedDuration", "Jump Duration"),
    ("_noteJumpStartBeatOffset", "Note Jump Offset"),
    ("_adaptiveSfx", "Adaptive SFX"),
    ("_energyType", "Energy Type"),
    ("_noFailOn0Energy", "No Fail"),
    ("_instaFail", "1 Life"),
    ("_failOnSaberClash", "Fail on Saber Clash"),
    ("_enabledObstacleType", "Enabled Obstacles"),
    ("_fastNotes", "Fast Notes"),
    ("_strictAngles", "Strict Angles"),
    ("_disappearingArrows", "Disappearing Arrows"),
    ("_ghostNotes", "Ghost Notes"),
    ("_noBombs", "No Bombs"),
    ("_songSpeed", "Song Speed"),
    ("_noArrows", "No Arrows"),
    ("_proMode", "Pro Mode"),
    ("_zenMode", "Zen Mode"),
    ("_smallCubes", "Small Notes"),
    ("_overrideEnvironments", "Override Default Environments"),
    ("_burnMarkTrailsEnabled", "Burn Mark Trails"),
    ("_forceZenModeWalls", "Force Zen Mode Walls"),
    ("_useCustomEnvironment", "Use Custom Environment"),
];

pub(super) const MOD_GROUPS: [&str; 3] = ["_countersPlus", "_uiTweaks", "_noteTweaks"];

pub(super) fn lookup(table: &[(&'static str, &'static str)], key: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, value)| *value)
}

pub(super) fn not_applied(path: &str) -> Option<&'static str> {
    lookup(&NOT_APPLIED, path)
}
