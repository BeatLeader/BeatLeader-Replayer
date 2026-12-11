//! cargo run -p bsr-card --example render -- <kind> <card.json> <fonts dir> <out.png> [width] [url=file ...]
//! `kind`: replay (a score's API answer), map, playlist, live or home. Each picture the card asks for is read from the
//! file given for its URL, else drawn without; prints the render and encode times.

use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("usage: render <kind> <card.json> <fonts dir> <out.png> [width] [url=file ...]");
        std::process::exit(2);
    }
    let read = |path: &str| std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));

    let json = String::from_utf8(read(&args[1])).unwrap();
    let preview = bsr_card::Preview::from_json(&args[0], &json)
        .unwrap_or_else(|e| panic!("{}: {e}", args[1]));
    // as the Worker loads them: until nothing is missing (the CJK fallback shows only after Noto Sans JP)
    let mut fonts = bsr_card::FontSet::default();
    loop {
        let missing = preview.missing_fonts(&fonts);
        if missing.is_empty() {
            break;
        }
        for name in missing {
            let data = read(&format!("{}/{name}", args[2])).leak();
            fonts.add(name, data).unwrap();
        }
    }
    let width = args.get(4).map_or(1200, |width| width.parse().unwrap());
    let files: Vec<(&str, &str)> = args
        .iter()
        .skip(5)
        .filter_map(|pair| pair.split_once('='))
        .collect();
    let urls = preview.image_urls();
    let bytes: Vec<Option<Vec<u8>>> = urls
        .iter()
        .map(|url| {
            let file = files.iter().find(|(known, _)| known == url);
            if file.is_none() {
                eprintln!("no picture for {url}");
            }
            file.map(|(_, path)| read(path))
        })
        .collect();
    let images = bsr_card::Images::new(urls, bytes.iter().map(Option::as_deref).collect());

    // the first draw also decodes the embedded masks, as a fresh worker isolate does
    for pass in ["cold", "warm"] {
        let start = Instant::now();
        let pixmap = bsr_card::draw(&preview, &images, &fonts, width).expect("drawing failed");
        let drawn = start.elapsed();
        let png = bsr_card::encode_png(&pixmap).unwrap();
        let encoded = start.elapsed() - drawn;
        std::fs::write(&args[3], &png).unwrap();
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
