use crate::hex;
use serde_json::{json, Value};

pub(crate) fn lighting() -> Value {
    let red = hex("#f01978", 1.0); // the JS DEFAULT_COLORS.redEventColor
    let blue = hex("#2064a8", 1.0); // DEFAULT_COLORS.blueEventColor
    let zero = [0.0f32; 4];
    // The `classic` block replaces LightSwitchEventEffect with the JS stage-colors.js transitions.
    let color_ref = |source: &str, m: [f32; 3]| json!({"source": source, "multiplier": [m[0], m[1], m[2], 1.0]});
    // [blue, red]: #2851b8 / #2064a8 and #ff1f81 / #f01978
    const BACK_MULT: [[f32; 3]; 2] = [[1.25, 0.81, 1.0952381], [1.0625, 1.24, 1.075]];
    // the JS bright variant / classic_bright of the normal color
    const EVENT_BRIGHT: [[f32; 3]; 2] = [[1.0294118, 1.0048095, 1.0], [1.0, 0.9496555, 1.0140056]];
    const BACK_BRIGHT: [[f32; 3]; 2] = [
        [0.6505947, 1.1042008, 0.9294118],
        [1.0, 0.8872305, 0.9810479],
    ];
    let switches: Vec<Value> = (0..5)
        .map(|t| {
            // BG_OFF, NEON_OFF
            let off = if t == 0 { hex("#081a0f", 1.0) } else { hex("#000000", 1.0) };
            let laser = t == 2 || t == 3;
            let (m, bright) = if t == 0 { (BACK_MULT, BACK_BRIGHT) } else { ([[1.0; 3]; 2], EVENT_BRIGHT) };
            let bright: Vec<[f32; 4]> = bright.iter().map(|b| [b[0], b[1], b[2], 1.0]).collect();
            json!({
                "eventType": t, "lightsId": t + 1, "offColorIntensity": 0.0, "lightOnStart": true,
                "classic": {"offColor": off, "brightSaturation": 0.6, "brightMultiplier": bright, "onDuration": 0.005, "fadeDuration": 0.5, "offDuration": if laser { 0.005 } else { 0.5 }, "startValue": if t == 1 || t == 4 { 5 } else { 1 }},
                "colors": {
                    "lightColor0": color_ref("EnvironmentColor0", m[0]), "lightColor1": color_ref("EnvironmentColor1", m[1]),
                    "highlightColor0": color_ref("EnvironmentColor0", m[0]), "highlightColor1": color_ref("EnvironmentColor1", m[1]),
                    "lightColor0Boost": color_ref("EnvironmentColor0Boost", m[0]), "lightColor1Boost": color_ref("EnvironmentColor1Boost", m[1]),
                    "highlightColor0Boost": color_ref("EnvironmentColor0Boost", m[0]), "highlightColor1Boost": color_ref("EnvironmentColor1Boost", m[1]),
                }
            })
        })
        .collect();
    json!({
        "objectStyle": "classic",
        "colorScheme": {
            "source": "classic (BeatSaber-Web-Replays origin/master defaults)", "supportsBoost": false,
            "color0": red, "color1": blue, "colorW": [0.7254902, 0.7254902, 0.7254902, 1.0],
            "color0Boost": zero, "color1Boost": zero, "colorWBoost": zero,
            // COLORS.BEAT_RED / BEAT_BLUE, DEFAULT_COLORS.wallColor
            "saberA": hex("#bf2121", 1.0), "saberB": hex("#2064a8", 1.0), "obstacle": hex("#f01978", 1.0)
        },
        "environmentColorAssets": {"EnvironmentColor1": "color0", "EnvironmentColor0": "color1", "EnvironmentColor1Boost": "color0Boost", "EnvironmentColor0Boost": "color1Boost"},
        "environmentSizeData": {"floorType": 0, "ceilingType": 0, "trackLaneType": 1},
        "switches": switches,
        "classicTwister": {},
        // the JS stage has no fog
        "fog": {"attenuation": 0.0, "offset": 0.0, "heightFogStartY": -300.0, "heightFogHeight": 10.0, "autoExposureLimit": 1000.0, "legacyAutoExposure": false, "noteSpawnIntensity": 1.0}
    })
}
