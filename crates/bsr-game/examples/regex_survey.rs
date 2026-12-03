//! Chroma Regex lookups of a map corpus through the lookup's two engines (lights::environment): the regex crate, else
//! fancy-regex for what it rejects. Input: JSON lines with a `pattern` member (`map` / `key` members are echoed).
//! Prints the patterns that leave the regex crate, with the engine that takes them (or none), and the counts.
//! `--time <ids.tsv>`: each fancy-regex pattern's is_match over the first column of a Chroma id dump, the fastest of 20
//! passes, and its match count.
//!
//! `cargo run --release -p bsr-game --example regex_survey -- <patterns.jsonl>... [--time <ids.tsv>]`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ids: Vec<String> = args.iter().position(|a| a == "--time").map_or(Vec::new(), |i| {
        let text = std::fs::read_to_string(&args[i + 1]).expect("ids file");
        text.lines().skip(1).filter_map(|l| l.split('\t').next()).map(str::to_string).collect()
    });
    let files: Vec<&String> = args.iter().enumerate().filter(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i - 1] != "--time")).map(|(_, a)| a).collect();
    let (mut total, mut plain, mut fancy, mut none) = (0, 0, 0, 0);
    let mut seen = std::collections::HashSet::new();
    for path in files {
        let text = std::fs::read_to_string(path).expect("patterns file");
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let row: serde_json::Value = serde_json::from_str(line).expect("a JSON line");
            let Some(p) = row["pattern"].as_str() else { continue };
            if !seen.insert(p.to_string()) {
                continue;
            }
            total += 1;
            if regex::Regex::new(p).is_ok() {
                plain += 1;
                continue;
            }
            let where_ = row.get("map").or_else(|| row.get("key")).map_or(String::new(), |v| v.to_string());
            match fancy_regex::Regex::new(p) {
                Ok(re) => {
                    fancy += 1;
                    println!("fancy-regex  {where_}  {p}");
                    if !ids.is_empty() {
                        let mut best = f64::INFINITY;
                        let mut hits = 0;
                        for _ in 0..20 {
                            let t0 = std::time::Instant::now();
                            hits = ids.iter().filter(|s| re.is_match(s).unwrap_or(false)).count();
                            best = best.min(t0.elapsed().as_secs_f64());
                        }
                        println!("  {} ids: {hits} match, {:.3} ms ({:.2} µs per id)", ids.len(), best * 1e3, best * 1e6 / ids.len() as f64);
                    }
                }
                Err(e) => {
                    none += 1;
                    println!("NEITHER ({e})  {where_}  {p}");
                }
            }
        }
    }
    println!("distinct patterns {total}: regex crate {plain}, fancy-regex {fancy}, neither {none}");
}
