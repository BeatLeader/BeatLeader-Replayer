//! cargo run -p bsr-card --example render -- <score.json> <fonts dir> <out.png> [width] [cover] [avatar] [effect]
//! Image arguments may be `-` for none; prints the render and encode times.

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!(
            "usage: render <score.json> <fonts dir> <out.png> [width] [cover] [avatar] [effect]"
        );
        std::process::exit(2);
    }
    let read = |path: &str| std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let optional = |index: usize| {
        args.get(index)
            .filter(|path| path.as_str() != "-")
            .map(|path| read(path))
    };

    let card = bsr_card::Card::from_score_json(&String::from_utf8(read(&args[0])).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", args[0]));
    // as the Worker loads them: until nothing is missing (the CJK fallback shows only after Noto Sans JP)
    let mut fonts = bsr_card::FontSet::default();
    loop {
        let missing = fonts.missing(card.texts());
        if missing.is_empty() {
            break;
        }
        for name in missing {
            let data = read(&format!("{}/{name}", args[1])).leak();
            fonts.add(name, data).unwrap();
        }
    }
    let width = args.get(3).map_or(1200, |width| width.parse().unwrap());
    let (cover, avatar, effect) = (optional(4), optional(5), optional(6));
    let images = bsr_card::CardImages {
        cover: cover.as_deref(),
        avatar: avatar.as_deref(),
        effect: effect.as_deref(),
    };

    // the first draw also decodes the embedded masks, as a fresh worker isolate does
    for pass in ["cold", "warm"] {
        let start = Instant::now();
        let pixmap = bsr_card::draw(&card, &images, &fonts, width).expect("drawing failed");
        let drawn = start.elapsed();
        let png = bsr_card::encode_png(&pixmap).unwrap();
        let encoded = start.elapsed() - drawn;
        std::fs::write(&args[2], &png).unwrap();
        println!(
            "{pass}: {}x{} draw {:.1} ms, png {:.1} ms, {} bytes",
            pixmap.width(),
            pixmap.height(),
            drawn.as_secs_f64() * 1000.0,
            encoded.as_secs_f64() * 1000.0,
            png.len()
        );
    }
}
