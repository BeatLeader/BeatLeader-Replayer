use bsr_shell_core::number::{js_parse_int, js_round};

pub fn to_hex(color: &[f64]) -> String {
    let mut hex = String::from("#");
    for i in 0..3 {
        let channel = color
            .get(i)
            .copied()
            .filter(|channel| !channel.is_nan() && *channel != 0.0)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        hex.push_str(&format!("{:02x}", js_round(channel * 255.0) as u32));
    }
    hex
}

pub fn from_hex(hex: &str) -> [f64; 3] {
    // String.prototype.slice clamps to the text's end.
    let chars: Vec<char> = hex.chars().collect();
    [1, 3, 5].map(|i| {
        let digits: String = chars[i.min(chars.len())..(i + 2).min(chars.len())]
            .iter()
            .collect();
        js_round(js_parse_int(&digits, 16) / 255.0 * 1000.0) / 1000.0
    })
}
