//! One palette for every frame; each frame after the first holds only the changed rectangle, the
//! rest transparent.

use std::path::Path;

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum Dither {
    None,
    Ordered,
}

const TRANSPARENT: u8 = 255;

pub fn encode(
    out: &Path,
    frames: &[Vec<u8>],
    width: u32,
    height: u32,
    delay: u16,
    dither: Dither,
) -> Result<u64, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", out.display());
    let (w, h) = (width as usize, height as usize);
    let nq = color_quant::NeuQuant::new(10, TRANSPARENT as usize, &frames.concat());
    let mut palette = nq.color_map_rgb();
    palette.resize(256 * 3, 0);
    let file = std::fs::File::create(out).map_err(|e| fail(&e))?;
    let mut enc = gif::Encoder::new(
        std::io::BufWriter::new(file),
        width as u16,
        height as u16,
        &palette,
    )
    .map_err(|e| fail(&e))?;
    enc.set_repeat(gif::Repeat::Infinite)
        .map_err(|e| fail(&e))?;
    let map = |rgba: &Vec<u8>| -> Vec<u8> {
        match dither {
            Dither::None => rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| nq.index_of(p) as u8)
                .collect(),
            Dither::Ordered => ordered(rgba, w, &nq),
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let per = frames.len().div_ceil(threads).max(1);
    let all: Vec<Vec<u8>> = std::thread::scope(|scope| {
        let jobs: Vec<_> = frames
            .chunks(per)
            .map(|chunk| scope.spawn(move || chunk.iter().map(map).collect::<Vec<_>>()))
            .collect();
        jobs.into_iter()
            .flat_map(|j| j.join().expect("palette mapping"))
            .collect()
    });
    let mut prev: Option<Vec<u8>> = None;
    for indices in all {
        let mut frame = gif::Frame {
            delay,
            dispose: gif::DisposalMethod::Keep,
            ..Default::default()
        };
        match &prev {
            None => {
                (frame.width, frame.height, frame.buffer) =
                    (width as u16, height as u16, indices.clone().into())
            }
            Some(prev) => {
                let changed = |i: usize| indices[i] != prev[i];
                let rows: Vec<usize> = (0..h)
                    .filter(|&y| (0..w).any(|x| changed(y * w + x)))
                    .collect();
                let cols: Vec<usize> = (0..w)
                    .filter(|&x| rows.iter().any(|&y| changed(y * w + x)))
                    .collect();
                let (x0, x1, y0, y1) = match (cols.first(), cols.last(), rows.first(), rows.last())
                {
                    (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) => (x0, x1, y0, y1),
                    _ => (0, 0, 0, 0),
                };
                let mut buffer = Vec::with_capacity((x1 - x0 + 1) * (y1 - y0 + 1));
                for y in y0..=y1 {
                    buffer.extend((x0..=x1).map(|x| {
                        if changed(y * w + x) {
                            indices[y * w + x]
                        } else {
                            TRANSPARENT
                        }
                    }));
                }
                (frame.left, frame.top, frame.width, frame.height) = (
                    x0 as u16,
                    y0 as u16,
                    (x1 - x0 + 1) as u16,
                    (y1 - y0 + 1) as u16,
                );
                frame.buffer = buffer.into();
                frame.transparent = Some(TRANSPARENT);
            }
        }
        enc.write_frame(&frame).map_err(|e| fail(&e))?;
        prev = Some(indices);
    }
    let mut file = enc.into_inner().map_err(|e| fail(&e))?;
    std::io::Write::flush(&mut file).map_err(|e| fail(&e))?;
    drop(file);
    Ok(std::fs::metadata(out).map_err(|e| fail(&e))?.len())
}

const BAYER8: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];

fn ordered(rgba: &[u8], width: usize, nq: &color_quant::NeuQuant) -> Vec<u8> {
    const AMPLITUDE: f32 = 10.0;
    rgba.as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let t = (BAYER8[(i / width) % 8][(i % width) % 8] as f32 + 0.5) / 64.0 - 0.5;
            let c = |k: usize| (p[k] as f32 + t * AMPLITUDE).round().clamp(0.0, 255.0) as u8;
            nq.index_of(&[c(0), c(1), c(2), 255]) as u8
        })
        .collect()
}
