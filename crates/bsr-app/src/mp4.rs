//! MP4 (ISO BMFF) without a crate. A fragmented file (`mvex`, samples in `moof` / `mdat` pairs: BeatLeader's YouTube
//! proxy serves DASH-style files) is rewritten as a progressive one, since Media Foundation's MP4 source opens a
//! fragmented file but reads none of its fragments: one track only, its sample table built from the fragments' `trun`s
//! (with `tfhd` / `trex` defaults), `mvex` dropped, the durations filled in, the samples laid out in one `mdat`.
//! [`Fragmented`] indexes the fragments as the download arrives. For decoders that take the coded samples
//! (VideoToolbox) it also gives the sample entry and each sample's bytes and times, as [`progressive_track`] does for a
//! progressive file.

// each platform's decoder uses its own part
#![allow(dead_code)]

/// A box's type, whole range (`start..end`) and payload start.
#[derive(Clone, Copy, Debug)]
struct Bx {
    kind: [u8; 4],
    start: usize,
    body: usize,
    end: usize,
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

/// The boxes in `b[from..to]`.
fn boxes(b: &[u8], from: usize, to: usize) -> Option<Vec<Bx>> {
    let mut out = Vec::new();
    let mut i = from;
    while i + 8 <= to {
        let size = u32_at(b, i)? as u64;
        let kind: [u8; 4] = b[i + 4..i + 8].try_into().ok()?;
        let (len, body) = match size {
            1 => (u64_at(b, i + 8)?, i + 16),
            0 => ((to - i) as u64, i + 8),
            s => (s, i + 8),
        };
        let end = i.checked_add(usize::try_from(len).ok()?)?;
        if len < 8 || end > to {
            return None;
        }
        out.push(Bx {
            kind,
            start: i,
            body,
            end,
        });
        i = end;
    }
    Some(out)
}

fn find(list: &[Bx], kind: &[u8; 4]) -> Option<Bx> {
    list.iter().copied().find(|x| &x.kind == kind)
}

fn child(b: &[u8], parent: Bx, kind: &[u8; 4]) -> Option<Bx> {
    find(&boxes(b, parent.body, parent.end)?, kind)
}

fn put_box(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
}

/// A full box's payload: version, flags, then `rest`.
fn full(version: u8, flags: u32, rest: &[u8]) -> Vec<u8> {
    let mut v = vec![
        version,
        (flags >> 16) as u8,
        (flags >> 8) as u8,
        flags as u8,
    ];
    v.extend_from_slice(rest);
    v
}

#[derive(Clone, Copy, Default)]
struct Sample {
    offset: usize,
    size: u32,
    duration: u32,
    sync: bool,
    cts: i32,
}

/// A copy of a container box with its children passed through `f` (Some: replaced, None: kept; an empty Vec drops it).
fn rebuild(b: &[u8], x: Bx, f: &mut dyn FnMut(Bx) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    for c in boxes(b, x.body, x.end)? {
        match f(c) {
            Some(bytes) => body.extend_from_slice(&bytes),
            None => body.extend_from_slice(&b[c.start..c.end]),
        }
    }
    let mut out = Vec::new();
    put_box(&mut out, &x.kind, &body);
    Some(out)
}

/// A header box (mvhd / tkhd / mdhd) with its duration field set (version 0: 32-bit; 1: 64-bit).
fn with_duration(b: &[u8], x: Bx, duration: u64) -> Vec<u8> {
    let mut body = b[x.body..x.end].to_vec();
    let v1 = body.first() == Some(&1);
    let at = match (&x.kind, v1) {
        (b"mvhd", false) | (b"mdhd", false) => 4 + 4 + 4 + 4,
        (b"mvhd", true) | (b"mdhd", true) => 4 + 8 + 8 + 4,
        (b"tkhd", false) => 4 + 4 + 4 + 4 + 4,
        (b"tkhd", true) => 4 + 8 + 8 + 4 + 4,
        _ => usize::MAX,
    };
    if v1 && at + 8 <= body.len() {
        body[at..at + 8].copy_from_slice(&duration.to_be_bytes());
    } else if !v1 && at + 4 <= body.len() {
        body[at..at + 4].copy_from_slice(&(duration.min(u32::MAX as u64) as u32).to_be_bytes());
    }
    let mut out = Vec::new();
    put_box(&mut out, &x.kind, &body);
    out
}

fn timescale(b: &[u8], x: Bx) -> Option<u32> {
    let v1 = b.get(x.body)? == &1;
    u32_at(b, x.body + if v1 { 4 + 16 } else { 4 + 8 })
}

/// The progressive form of a fragmented MP4, or None when it is not one this reads (the caller keeps the bytes).
#[cfg_attr(not(test), allow(dead_code))]
pub fn defragment(b: &[u8]) -> Option<Vec<u8>> {
    let top = boxes(b, 0, b.len())?;
    let moov = find(&top, b"moov")?;
    let (trak, defaults) = fragmented_track(b, moov)?;
    let mut samples: Vec<Sample> = Vec::new();
    for m in top.iter().filter(|x| &x.kind == b"moof") {
        samples.extend(moof_samples(b, *m, defaults, 0)?.0);
    }
    progressive(b, moov, trak, &samples, b)
}

/// A fragmented MP4 indexed as its bytes arrive: the moov's one track, then each complete moof + mdat pair as a fragment
/// (its start: tfdt, else the previous fragment's end). `progressive`: a moov without mvex.
#[derive(Default)]
pub struct Fragmented {
    next: usize,
    moov: Option<Bx>,
    trak: Option<Bx>,
    defaults: (u32, u32, u32),
    scale: f64,
    pub duration: f64,
    pub progressive: bool,
    moof: Option<Bx>,
    pub frags: Vec<Frag>,
    /// The sidx references: each subsegment's (start s, end s, file offset, size), for a far seek's range request.
    pub sidx: Vec<(f64, f64, u64, u64)>,
    /// The file offset this index's buffer starts at (0: the file itself, else a range request's).
    pub shift: u64,
}

pub struct Frag {
    pub start: f64,
    pub end: f64,
    samples: Vec<Sample>,
}

impl Fragmented {
    /// The top-level boxes of `b` (the bytes so far) completed since the last call; Err: not an MP4 this reads.
    pub fn feed(&mut self, b: &[u8]) -> Result<(), String> {
        loop {
            let i = self.next;
            if i + 8 > b.len() {
                return Ok(());
            }
            let size = u64::from(u32_at(b, i).unwrap_or(0));
            let kind: [u8; 4] = b[i + 4..i + 8].try_into().unwrap_or(*b"    ");
            let (len, body) = match size {
                1 => match u64_at(b, i + 8) {
                    Some(l) => (l, i + 16),
                    None => return Ok(()),
                },
                // to the end of the file: known only at its end
                0 => return Ok(()),
                s => (s, i + 8),
            };
            if len < 8 {
                return Err(format!("a broken box at {i}"));
            }
            let end = i + usize::try_from(len).map_err(|_| "a box too long")?;
            if end > b.len() {
                return Ok(());
            }
            let x = Bx {
                kind,
                start: i,
                body,
                end,
            };
            match &kind {
                b"moov" => match fragmented_track(b, x) {
                    Some((trak, d)) => {
                        let mdhd = child(b, child(b, trak, b"mdia").ok_or("no mdia")?, b"mdhd")
                            .ok_or("no mdhd")?;
                        self.scale = f64::from(timescale(b, mdhd).ok_or("no timescale")?.max(1));
                        self.moov = Some(x);
                        self.trak = Some(trak);
                        self.defaults = d;
                        // mvex's mehd: the whole length in the movie's timescale
                        let movie = f64::from(
                            child(b, x, b"mvhd")
                                .and_then(|h| timescale(b, h))
                                .unwrap_or(1)
                                .max(1),
                        );
                        if let Some(mehd) = child(b, x, b"mvex").and_then(|m| child(b, m, b"mehd"))
                        {
                            let d = if b.get(mehd.body) == Some(&1) {
                                u64_at(b, mehd.body + 4)
                            } else {
                                u32_at(b, mehd.body + 4).map(u64::from)
                            };
                            self.duration = d.map_or(0.0, |d| d as f64 / movie);
                        }
                    }
                    None => self.progressive = true,
                },
                b"sidx" if self.sidx.is_empty() => {
                    // 12 bytes per reference (size, duration); offsets count from the box's end plus first_offset
                    let v1 = b.get(x.body) == Some(&1);
                    let scale = f64::from(u32_at(b, x.body + 8).unwrap_or(1).max(1));
                    let (ept, first) = if v1 {
                        (
                            u64_at(b, x.body + 12).unwrap_or(0),
                            u64_at(b, x.body + 20).unwrap_or(0),
                        )
                    } else {
                        (
                            u64::from(u32_at(b, x.body + 12).unwrap_or(0)),
                            u64::from(u32_at(b, x.body + 16).unwrap_or(0)),
                        )
                    };
                    let at = x.body + 12 + if v1 { 16 } else { 8 } + 2;
                    let count = b
                        .get(at..at + 2)
                        .map_or(0, |c| u16::from_be_bytes([c[0], c[1]]) as usize);
                    let (mut t, mut off) = (ept, x.end as u64 + self.shift + first);
                    for k in 0..count {
                        let (Some(size), Some(dur)) =
                            (u32_at(b, at + 2 + 12 * k), u32_at(b, at + 2 + 12 * k + 4))
                        else {
                            break;
                        };
                        let size = u64::from(size & 0x7fff_ffff);
                        self.sidx.push((
                            t as f64 / scale,
                            (t + u64::from(dur)) as f64 / scale,
                            off,
                            size,
                        ));
                        t += u64::from(dur);
                        off += size;
                    }
                    if self.duration == 0.0 {
                        self.duration = (t - ept) as f64 / scale;
                    }
                }
                b"moof" => self.moof = Some(x),
                b"mdat" => {
                    if let (Some(m), Some(_)) = (self.moof.take(), self.trak) {
                        let (samples, tfdt) = moof_samples(b, m, self.defaults, self.shift)
                            .ok_or_else(|| format!("a broken fragment at {}", m.start))?;
                        let start = tfdt.map_or_else(
                            || self.frags.last().map_or(0.0, |f| f.end),
                            |t| t as f64 / self.scale,
                        );
                        let span: u64 = samples.iter().map(|s| u64::from(s.duration)).sum();
                        self.frags.push(Frag {
                            start,
                            end: start + span as f64 / self.scale,
                            samples,
                        });
                    }
                }
                _ => {}
            }
            self.next = end;
        }
    }

    /// Fragment `k` as a progressive file (its times from 0: add its start).
    pub fn segment(&self, b: &[u8], k: usize) -> Option<Vec<u8>> {
        progressive(b, self.moov?, self.trak?, &self.frags.get(k)?.samples, b)
    }

    /// An empty index for a range request's bytes (starting at file offset `shift`, on a moof), with this file's movie
    /// header and defaults.
    pub fn range(&self, shift: u64) -> Fragmented {
        Fragmented {
            next: 0,
            moov: self.moov,
            trak: self.trak,
            defaults: self.defaults,
            scale: self.scale,
            duration: self.duration,
            progressive: false,
            moof: None,
            frags: Vec::new(),
            sidx: Vec::new(),
            shift,
        }
    }

    /// Fragment `k` as a progressive file: its samples from `data`, the movie header from the file's start `head`.
    pub fn segment_of(&self, head: &[u8], data: &[u8], k: usize) -> Option<Vec<u8>> {
        progressive(
            head,
            self.moov?,
            self.trak?,
            &self.frags.get(k)?.samples,
            data,
        )
    }

    /// The track's sample entry (the movie header in `head`, the file's start).
    pub fn entry(&self, head: &[u8]) -> Option<Entry> {
        entry_of(head, self.trak?)
    }

    /// Fragment `k`'s samples (offsets into this index's buffer), timed from its first decode time with the edit list's
    /// `shift` taken off the presentation times, as a progressive file of the fragment plays them.
    pub fn samples(&self, k: usize, shift: f64) -> Option<Vec<VSample>> {
        let f = self.frags.get(k)?;
        Some(timed(&f.samples, self.scale, shift))
    }
}

/// A coded video sample, times in s; `sync`: decodable on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VSample {
    pub offset: usize,
    pub size: usize,
    pub dts: f64,
    pub pts: f64,
    pub dur: f64,
    pub sync: bool,
}

/// A video track's sample entry: the codec's fourcc (avc1, vp09, ...), the coded size, the configuration box (avcC,
/// vpcC, ...), the edit list's media start (s, taken off the presentation times) and the track's timescale.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub codec: [u8; 4],
    pub width: u32,
    pub height: u32,
    pub config_kind: [u8; 4],
    pub config: Vec<u8>,
    pub shift: f64,
    pub scale: f64,
}

/// The samples' times from their durations and composition offsets (in `scale` units), the first decode time 0.
fn timed(samples: &[Sample], scale: f64, shift: f64) -> Vec<VSample> {
    let mut dts = 0i64;
    samples
        .iter()
        .map(|s| {
            let v = VSample {
                offset: s.offset,
                size: s.size as usize,
                dts: dts as f64 / scale,
                pts: (dts + i64::from(s.cts)) as f64 / scale - shift,
                dur: f64::from(s.duration) / scale,
                sync: s.sync,
            };
            dts += i64::from(s.duration);
            v
        })
        .collect()
}

/// `trak`'s first sample entry and its edit list's start.
fn entry_of(b: &[u8], trak: Bx) -> Option<Entry> {
    let mdia = child(b, trak, b"mdia")?;
    let scale = f64::from(timescale(b, child(b, mdia, b"mdhd")?)?.max(1));
    let stbl = child(b, child(b, mdia, b"minf")?, b"stbl")?;
    let stsd = child(b, stbl, b"stsd")?;
    // stsd: version / flags, the entry count, then the entries
    let e = *boxes(b, stsd.body + 8, stsd.end)?.first()?;
    // a VisualSampleEntry's fields take 78 bytes (width at 24, height at 26), then come its boxes
    let u16_at = |i: usize| b.get(i..i + 2).map(|v| u16::from_be_bytes([v[0], v[1]]));
    let (width, height) = (
        u32::from(u16_at(e.body + 24)?),
        u32::from(u16_at(e.body + 26)?),
    );
    let kids = boxes(b, e.body + 78, e.end).unwrap_or_default();
    let config = kids
        .iter()
        .find(|k| matches!(&k.kind, b"avcC" | b"hvcC" | b"vpcC" | b"av1C"));
    let mut shift = 0.0;
    if let Some(elst) = child(b, trak, b"edts").and_then(|edts| child(b, edts, b"elst")) {
        // the first edit that is not empty: its media time (an empty edit, -1, only delays the start: not read)
        let v1 = b.get(elst.body) == Some(&1);
        let count = u32_at(b, elst.body + 4).unwrap_or(0) as usize;
        let step = if v1 { 20 } else { 12 };
        for k in 0..count.min(4) {
            let at = elst.body + 8 + k * step;
            let media = if v1 {
                u64_at(b, at + 8).map(|m| m as i64)
            } else {
                u32_at(b, at + 4).map(|m| i64::from(m as i32))
            };
            match media {
                Some(m) if m >= 0 => {
                    shift = m as f64 / scale;
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
    }
    Some(Entry {
        codec: e.kind,
        width,
        height,
        config_kind: config.map_or(*b"    ", |c| c.kind),
        config: config
            .map(|c| b[c.body..c.end].to_vec())
            .unwrap_or_default(),
        shift,
        scale,
    })
}

/// A progressive MP4's first video track: its sample entry, every sample from the sample table, its length (s). None for
/// a fragmented file or one this does not read.
pub fn progressive_track(b: &[u8]) -> Option<(Entry, Vec<VSample>, f64)> {
    let moov = find(&boxes(b, 0, b.len())?, b"moov")?;
    let kids = boxes(b, moov.body, moov.end)?;
    if find(&kids, b"mvex").is_some() {
        return None;
    }
    let trak = kids
        .iter()
        .copied()
        .filter(|x| &x.kind == b"trak")
        .find(|t| {
            let hdlr = child(b, *t, b"mdia").and_then(|m| child(b, m, b"hdlr"));
            hdlr.and_then(|h| b.get(h.body + 8..h.body + 12)) == Some(b"vide")
        })?;
    let entry = entry_of(b, trak)?;
    let mdia = child(b, trak, b"mdia")?;
    let stbl = child(b, child(b, mdia, b"minf")?, b"stbl")?;
    let st = boxes(b, stbl.body, stbl.end)?;
    // the sizes
    let stsz = find(&st, b"stsz")?;
    let fixed = u32_at(b, stsz.body + 4)?;
    let n = u32_at(b, stsz.body + 8)? as usize;
    if n == 0 || n > 10_000_000 {
        return None;
    }
    let sizes: Vec<u32> = if fixed != 0 {
        vec![fixed; n]
    } else {
        (0..n)
            .map(|i| u32_at(b, stsz.body + 12 + 4 * i))
            .collect::<Option<_>>()?
    };
    // the durations
    let stts = find(&st, b"stts")?;
    let mut durations = Vec::with_capacity(n);
    for k in 0..u32_at(b, stts.body + 4)? as usize {
        let (count, delta) = (
            u32_at(b, stts.body + 8 + 8 * k)?,
            u32_at(b, stts.body + 12 + 8 * k)?,
        );
        durations.extend(std::iter::repeat_n(
            delta,
            (count as usize).min(n - durations.len().min(n)),
        ));
    }
    durations.resize(n, durations.last().copied().unwrap_or(1));
    // the composition offsets (version 1: signed)
    let mut cts = vec![0i32; n];
    if let Some(ctts) = find(&st, b"ctts") {
        let v1 = b.get(ctts.body) == Some(&1);
        let mut i = 0;
        for k in 0..u32_at(b, ctts.body + 4)? as usize {
            let (count, off) = (
                u32_at(b, ctts.body + 8 + 8 * k)?,
                u32_at(b, ctts.body + 12 + 8 * k)?,
            );
            let off = if v1 {
                off as i32
            } else {
                off.min(i32::MAX as u32) as i32
            };
            for _ in 0..count {
                if i < n {
                    cts[i] = off;
                    i += 1;
                }
            }
        }
    }
    // the sync samples (no stss: every sample)
    let mut sync = vec![true; n];
    if let Some(stss) = find(&st, b"stss") {
        sync = vec![false; n];
        for k in 0..u32_at(b, stss.body + 4)? as usize {
            let s = u32_at(b, stss.body + 8 + 4 * k)? as usize;
            if (1..=n).contains(&s) {
                sync[s - 1] = true;
            }
        }
    }
    // the chunks' offsets and samples per chunk
    let chunks: Vec<u64> = if let Some(co) = find(&st, b"stco") {
        (0..u32_at(b, co.body + 4)? as usize)
            .map(|k| u32_at(b, co.body + 8 + 4 * k).map(u64::from))
            .collect::<Option<_>>()?
    } else {
        let co = find(&st, b"co64")?;
        (0..u32_at(b, co.body + 4)? as usize)
            .map(|k| u64_at(b, co.body + 8 + 8 * k))
            .collect::<Option<_>>()?
    };
    let stsc = find(&st, b"stsc")?;
    let runs: Vec<(u32, u32)> = (0..u32_at(b, stsc.body + 4)? as usize)
        .map(|k| {
            Some((
                u32_at(b, stsc.body + 8 + 12 * k)?,
                u32_at(b, stsc.body + 12 + 12 * k)?,
            ))
        })
        .collect::<Option<_>>()?;
    let mut samples: Vec<Sample> = Vec::with_capacity(n);
    for (c, &start) in chunks.iter().enumerate() {
        let chunk = c as u32 + 1;
        let per = runs.iter().rev().find(|r| r.0 <= chunk).map_or(1, |r| r.1);
        let mut off = usize::try_from(start).ok()?;
        for _ in 0..per {
            let i = samples.len();
            if i >= n {
                break;
            }
            if off.checked_add(sizes[i] as usize)? > b.len() {
                return None;
            }
            samples.push(Sample {
                offset: off,
                size: sizes[i],
                duration: durations[i],
                sync: sync[i],
                cts: cts[i],
            });
            off += sizes[i] as usize;
        }
    }
    if samples.len() < n {
        return None;
    }
    let total: u64 = samples.iter().map(|s| u64::from(s.duration)).sum();
    let out = timed(&samples, entry.scale, entry.shift);
    Some((entry.clone(), out, total as f64 / entry.scale))
}

/// A fragmented moov's one track and its trex defaults (duration, size, flags); None: not fragmented, or not one track.
fn fragmented_track(b: &[u8], moov: Bx) -> Option<(Bx, (u32, u32, u32))> {
    let moov_kids = boxes(b, moov.body, moov.end)?;
    let mvex = find(&moov_kids, b"mvex")?;
    let traks: Vec<Bx> = moov_kids
        .iter()
        .copied()
        .filter(|x| &x.kind == b"trak")
        .collect();
    if traks.len() != 1 {
        return None;
    }
    let trex = child(b, mvex, b"trex")?;
    // trex: version/flags, track_ID, default description index, duration, size, flags
    Some((
        traks[0],
        (
            u32_at(b, trex.body + 12)?,
            u32_at(b, trex.body + 16)?,
            u32_at(b, trex.body + 20)?,
        ),
    ))
}

/// A moof's samples (their bytes' places in `b`) and its traf's tfdt (baseMediaDecodeTime), when it has one.
fn moof_samples(
    b: &[u8],
    m: Bx,
    (d_dur, d_size, d_flags): (u32, u32, u32),
    shift: u64,
) -> Option<(Vec<Sample>, Option<u64>)> {
    let mut samples = Vec::new();
    let mut tfdt = None;
    {
        for traf in boxes(b, m.body, m.end)?
            .into_iter()
            .filter(|x| &x.kind == b"traf")
        {
            if let Some(t) = child(b, traf, b"tfdt") {
                tfdt = if b.get(t.body) == Some(&1) {
                    u64_at(b, t.body + 4)
                } else {
                    u32_at(b, t.body + 4).map(u64::from)
                };
            }
            let kids = boxes(b, traf.body, traf.end)?;
            let tfhd = find(&kids, b"tfhd")?;
            let tf = u32_at(b, tfhd.body)? & 0x00ff_ffff;
            let mut at = tfhd.body + 8;
            let mut base = m.start as u64;
            if tf & 0x1 != 0 {
                // an explicit base is a file offset: made relative to this buffer
                base = u64_at(b, at)?.checked_sub(shift)?;
                at += 8;
            }
            if tf & 0x2 != 0 {
                at += 4;
            }
            let mut dur = d_dur;
            let mut size = d_size;
            let mut flags = d_flags;
            if tf & 0x8 != 0 {
                dur = u32_at(b, at)?;
                at += 4;
            }
            if tf & 0x10 != 0 {
                size = u32_at(b, at)?;
                at += 4;
            }
            if tf & 0x20 != 0 {
                flags = u32_at(b, at)?;
            }
            for trun in kids.iter().filter(|x| &x.kind == b"trun") {
                let vf = u32_at(b, trun.body)?;
                let (version, rf) = (vf >> 24, vf & 0x00ff_ffff);
                let count = u32_at(b, trun.body + 4)? as usize;
                let mut at = trun.body + 8;
                let mut data = base;
                if rf & 0x1 != 0 {
                    data = (base as i64 + i64::from(u32_at(b, at)? as i32)) as u64;
                    at += 4;
                }
                let mut first = None;
                if rf & 0x4 != 0 {
                    first = Some(u32_at(b, at)?);
                    at += 4;
                }
                let mut off = usize::try_from(data).ok()?;
                for k in 0..count {
                    let mut s = Sample {
                        duration: dur,
                        size,
                        ..Sample::default()
                    };
                    let mut fl = if k == 0 {
                        first.unwrap_or(flags)
                    } else {
                        flags
                    };
                    if rf & 0x100 != 0 {
                        s.duration = u32_at(b, at)?;
                        at += 4;
                    }
                    if rf & 0x200 != 0 {
                        s.size = u32_at(b, at)?;
                        at += 4;
                    }
                    if rf & 0x400 != 0 {
                        fl = u32_at(b, at)?;
                        at += 4;
                    }
                    if rf & 0x800 != 0 {
                        let v = u32_at(b, at)?;
                        s.cts = if version == 0 {
                            v.min(i32::MAX as u32) as i32
                        } else {
                            v as i32
                        };
                        at += 4;
                    }
                    s.sync = fl & 0x0001_0000 == 0;
                    s.offset = off;
                    off = off.checked_add(s.size as usize)?;
                    if off > b.len() {
                        return None;
                    }
                    samples.push(s);
                }
            }
        }
    }
    Some((samples, tfdt))
}

/// A progressive file of `samples` with moov's track (its sample description, edit list, handler kept). `b` holds the
/// movie header, `sample_bytes` the samples (the same bytes, or a range request's).
fn progressive(
    b: &[u8],
    moov: Bx,
    trak: Bx,
    samples: &[Sample],
    sample_bytes: &[u8],
) -> Option<Vec<u8>> {
    if samples.is_empty() {
        return None;
    }
    let samples: Vec<Sample> = samples.to_vec();
    // the sample table
    let n = samples.len() as u32;
    let mut stts = Vec::new();
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for s in &samples {
        match runs.last_mut() {
            Some(r) if r.1 == s.duration => r.0 += 1,
            _ => runs.push((1, s.duration)),
        }
    }
    stts.extend_from_slice(&(runs.len() as u32).to_be_bytes());
    for (c, d) in &runs {
        stts.extend_from_slice(&c.to_be_bytes());
        stts.extend_from_slice(&d.to_be_bytes());
    }
    let any_cts = samples.iter().any(|s| s.cts != 0);
    let negative = samples.iter().any(|s| s.cts < 0);
    let mut ctts = Vec::new();
    if any_cts {
        let mut cr: Vec<(u32, i32)> = Vec::new();
        for s in &samples {
            match cr.last_mut() {
                Some(r) if r.1 == s.cts => r.0 += 1,
                _ => cr.push((1, s.cts)),
            }
        }
        ctts.extend_from_slice(&(cr.len() as u32).to_be_bytes());
        for (c, o) in &cr {
            ctts.extend_from_slice(&c.to_be_bytes());
            ctts.extend_from_slice(&o.to_be_bytes());
        }
    }
    let syncs: Vec<u32> = samples
        .iter()
        .enumerate()
        .filter(|(_, s)| s.sync)
        .map(|(i, _)| i as u32 + 1)
        .collect();
    let mut stss = Vec::new();
    stss.extend_from_slice(&(syncs.len() as u32).to_be_bytes());
    for i in &syncs {
        stss.extend_from_slice(&i.to_be_bytes());
    }
    let mut stsz = vec![0, 0, 0, 0];
    stsz.extend_from_slice(&n.to_be_bytes());
    for s in &samples {
        stsz.extend_from_slice(&s.size.to_be_bytes());
    }
    let mut stsc = Vec::new();
    stsc.extend_from_slice(&1u32.to_be_bytes());
    stsc.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]);
    let total: u64 = samples.iter().map(|s| u64::from(s.duration)).sum();
    // the moov, with the chunk offsets (one sample a chunk) filled in once its own size is known
    let mdia = child(b, trak, b"mdia")?;
    let mdhd = child(b, mdia, b"mdhd")?;
    let track_scale = timescale(b, mdhd)?;
    let movie_scale = timescale(b, child(b, moov, b"mvhd")?)?;
    let movie_total = if track_scale > 0 {
        total * u64::from(movie_scale) / u64::from(track_scale)
    } else {
        0
    };
    let build = |offsets: &[u64]| -> Option<Vec<u8>> {
        let mut co64 = Vec::new();
        co64.extend_from_slice(&(offsets.len() as u32).to_be_bytes());
        for o in offsets {
            co64.extend_from_slice(&o.to_be_bytes());
        }
        let mut stbl_of = |x: Bx| -> Option<Vec<u8>> {
            let mut out = Vec::new();
            match &x.kind {
                b"stsd" => return None,
                b"stts" => put_box(&mut out, b"stts", &full(0, 0, &stts)),
                b"stsc" => put_box(&mut out, b"stsc", &full(0, 0, &stsc)),
                b"stsz" => put_box(&mut out, b"stsz", &full(0, 0, &stsz)),
                b"stco" | b"co64" => {
                    put_box(&mut out, b"co64", &full(0, 0, &co64));
                    if !ctts.is_empty() {
                        put_box(&mut out, b"ctts", &full(u8::from(negative), 0, &ctts));
                    }
                    if syncs.len() < samples.len() {
                        put_box(&mut out, b"stss", &full(0, 0, &stss));
                    }
                }
                // the old ctts / stss go: the new ones follow co64
                _ => {}
            }
            Some(out)
        };
        let mut minf_of = |x: Bx| {
            if &x.kind == b"stbl" {
                rebuild(b, x, &mut stbl_of)
            } else {
                None
            }
        };
        let mut mdia_of = |x: Bx| match &x.kind {
            b"mdhd" => Some(with_duration(b, x, total)),
            b"minf" => rebuild(b, x, &mut minf_of),
            _ => None,
        };
        let mut trak_of = |x: Bx| match &x.kind {
            b"tkhd" => Some(with_duration(b, x, movie_total)),
            b"mdia" => rebuild(b, x, &mut mdia_of),
            _ => None,
        };
        let mut moov_of = |x: Bx| match &x.kind {
            b"mvhd" => Some(with_duration(b, x, movie_total)),
            b"mvex" => Some(Vec::new()),
            b"trak" => rebuild(b, x, &mut trak_of),
            _ => None,
        };
        rebuild(b, moov, &mut moov_of)
    };
    let mut ftyp = Vec::new();
    put_box(&mut ftyp, b"ftyp", b"isom\0\0\x02\0isomiso2avc1mp41");
    let moov_len = build(&vec![0; samples.len()])?.len();
    let data: u64 = samples.iter().map(|s| u64::from(s.size)).sum();
    let mdat_start = (ftyp.len() + moov_len) as u64 + 16;
    let mut offsets = Vec::with_capacity(samples.len());
    let mut at = mdat_start;
    for s in &samples {
        offsets.push(at);
        at += u64::from(s.size);
    }
    let moov2 = build(&offsets)?;
    let mut out = Vec::with_capacity(ftyp.len() + moov2.len() + 16 + data as usize);
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&moov2);
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(&(data + 16).to_be_bytes());
    for s in &samples {
        out.extend_from_slice(sample_bytes.get(s.offset..s.offset + s.size as usize)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        put_box(&mut v, kind, body);
        v
    }

    fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
        parts.concat()
    }

    /// The same file fed in 7-byte pieces: two fragments (their times by the trex duration at 30000), each a progressive
    /// file of its own samples.
    #[test]
    fn reads_fragments_as_they_arrive() {
        let file = sample_file();
        let mut f = Fragmented::default();
        let mut n = 0;
        while n < file.len() {
            n = (n + 7).min(file.len());
            f.feed(&file[..n]).unwrap();
        }
        assert!(!f.progressive);
        assert_eq!(f.frags.len(), 2);
        assert_eq!(
            (f.frags[0].start, f.frags[1].start),
            (0.0, 3.0 * 1001.0 / 30000.0)
        );
        let seg = f.segment(&file, 1).unwrap();
        let top = boxes(&seg, 0, seg.len()).unwrap();
        let moov = find(&top, b"moov").unwrap();
        let stbl = child(
            &seg,
            child(
                &seg,
                child(&seg, child(&seg, moov, b"trak").unwrap(), b"mdia").unwrap(),
                b"minf",
            )
            .unwrap(),
            b"stbl",
        )
        .unwrap();
        let stsz = child(&seg, stbl, b"stsz").unwrap();
        assert_eq!(u32_at(&seg, stsz.body + 8), Some(2));
        let co64 = child(&seg, stbl, b"co64").unwrap();
        let o = u64_at(&seg, co64.body + 8).unwrap() as usize;
        assert!(seg[o..o + 4].iter().all(|b| *b == 20));
    }

    /// A fragmented file of two fragments (3 + 2 samples, the 4th not a sync sample, composition offsets in the first),
    /// defragmented: its table read back points at each sample's bytes in order, the durations filled in.
    #[test]
    fn defragments() {
        let file = sample_file();
        let out = defragment(&file).expect("defragmented");
        check_defragmented(&out);
    }

    /// The samples with their times: each fragment's on its own timeline, the edit list's start (1001 at 30000) taken
    /// off the presentation times; the defragmented file's table read back the same way, on one timeline.
    #[test]
    fn samples_and_their_times() {
        let file = sample_file();
        let mut f = Fragmented::default();
        f.feed(&file).unwrap();
        let e = f.entry(&file).expect("the sample entry");
        assert_eq!(
            (
                &e.codec,
                e.width,
                e.height,
                &e.config_kind,
                e.config.as_slice()
            ),
            (b"avc1", 64, 48, b"avcC", &[1u8, 0x4d, 0, 0x1f, 0xff][..])
        );
        assert!((e.shift - 1001.0 / 30000.0).abs() < 1e-12);
        let tick = 1001.0 / 30000.0;
        let s0 = f.samples(0, e.shift).unwrap();
        assert_eq!(s0.iter().map(|s| s.size).collect::<Vec<_>>(), vec![5, 7, 3]);
        assert_eq!(
            s0.iter().map(|s| s.sync).collect::<Vec<_>>(),
            vec![true, false, false]
        );
        for (i, s) in s0.iter().enumerate() {
            // composition offsets of one tick each, the edit list's tick taken off
            assert!(
                (s.pts - i as f64 * tick).abs() < 1e-9
                    && (s.dts - i as f64 * tick).abs() < 1e-9
                    && (s.dur - tick).abs() < 1e-9
            );
            assert!(file[s.offset..s.offset + s.size]
                .iter()
                .all(|b| *b == 10 + i as u8));
        }
        let s1 = f.samples(1, e.shift).unwrap();
        assert_eq!(
            s1.iter().map(|s| s.sync).collect::<Vec<_>>(),
            vec![false, false]
        );
        assert!((s1[0].pts + tick).abs() < 1e-9 && (s1[1].pts).abs() < 1e-9);
        let out = defragment(&file).unwrap();
        let (e2, all, length) = progressive_track(&out).expect("the progressive table");
        assert_eq!(e2, e);
        assert!((length - 5.0 * tick).abs() < 1e-9);
        assert_eq!(
            all.iter().map(|s| s.size).collect::<Vec<_>>(),
            vec![5, 7, 3, 4, 6]
        );
        assert_eq!(
            all.iter().map(|s| s.sync).collect::<Vec<_>>(),
            vec![true, false, false, false, false]
        );
        let fills = [10u8, 11, 12, 20, 21];
        for (i, s) in all.iter().enumerate() {
            assert!(
                out[s.offset..s.offset + s.size]
                    .iter()
                    .all(|b| *b == fills[i]),
                "sample {i}"
            );
            let cts = if i < 3 { tick } else { 0.0 };
            assert!(
                (s.pts - (i as f64 * tick + cts - tick)).abs() < 1e-9,
                "sample {i} pts {}",
                s.pts
            );
        }
        // a fragmented file has no progressive table
        assert!(progressive_track(&file).is_none());
    }

    fn sample_file() -> Vec<u8> {
        let mvhd = bx(
            b"mvhd",
            &full(
                0,
                0,
                &[
                    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x03, 0xe8, 0, 0, 0, 0, 0, 1, 0, 0,
                ],
            ),
        );
        let tkhd = bx(b"tkhd", &full(0, 3, &[0; 80]));
        let mdhd = bx(
            b"mdhd",
            &full(
                0,
                0,
                &[
                    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x75, 0x30, 0, 0, 0, 0, 0x55, 0xc4, 0, 0,
                ],
            ),
        );
        // an avc1 sample entry 64 x 48 with its avcC, and an edit list starting at 1001
        let mut visual = vec![0u8; 78];
        visual[7] = 1;
        visual[24..28].copy_from_slice(&[0, 64, 0, 48]);
        visual.extend_from_slice(&bx(b"avcC", &[1, 0x4d, 0, 0x1f, 0xff]));
        let stsd = bx(
            b"stsd",
            &full(0, 0, &cat(&[vec![0, 0, 0, 1], bx(b"avc1", &visual)])),
        );
        let edts = bx(
            b"edts",
            &bx(
                b"elst",
                &full(
                    0,
                    0,
                    &[0, 0, 0, 1, 0, 0, 0x13, 0x8b, 0, 0, 0x03, 0xe9, 0, 1, 0, 0],
                ),
            ),
        );
        let stbl = bx(
            b"stbl",
            &cat(&[
                stsd,
                bx(b"stts", &full(0, 0, &[0; 4])),
                bx(b"stsc", &full(0, 0, &[0; 4])),
                bx(b"stsz", &full(0, 0, &[0; 8])),
                bx(b"stco", &full(0, 0, &[0; 4])),
            ]),
        );
        let minf = bx(b"minf", &cat(&[bx(b"vmhd", &full(0, 1, &[0; 8])), stbl]));
        let trak = bx(
            b"trak",
            &cat(&[
                tkhd,
                edts,
                bx(
                    b"mdia",
                    &cat(&[mdhd, bx(b"hdlr", &full(0, 0, b"\0\0\0\0vide")), minf]),
                ),
            ]),
        );
        let trex = bx(
            b"trex",
            &full(
                0,
                0,
                &[
                    0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0x03, 0xe9, 0, 0, 0, 0, 0, 0x01, 0, 0,
                ],
            ),
        );
        let moov = bx(b"moov", &cat(&[mvhd, trak, bx(b"mvex", &trex)]));
        let ftyp = bx(b"ftyp", b"dash\0\0\0\0iso6mp41");
        // a fragment: tfhd default-base-is-moof (0x020000), a trun with data offset, first sample flags, sizes, cts
        let frag = |sizes: &[u32], first_sync: bool, cts: bool, fill: u8| -> Vec<u8> {
            let mut trun_body = Vec::new();
            let flags = 0x1 | 0x4 | 0x200 | if cts { 0x800 } else { 0 };
            trun_body.extend_from_slice(&(sizes.len() as u32).to_be_bytes());
            trun_body.extend_from_slice(&0u32.to_be_bytes()); // data offset, patched below
            trun_body.extend_from_slice(
                &(if first_sync {
                    0x0200_0000u32
                } else {
                    0x0101_0000
                })
                .to_be_bytes(),
            );
            for s in sizes {
                trun_body.extend_from_slice(&s.to_be_bytes());
                if cts {
                    trun_body.extend_from_slice(&1001u32.to_be_bytes());
                }
            }
            let trun = bx(b"trun", &full(0, flags, &trun_body));
            let tfhd = bx(b"tfhd", &full(0, 0x020000, &[0, 0, 0, 1]));
            let mut moof = bx(b"moof", &bx(b"traf", &cat(&[tfhd, trun])));
            let off = (moof.len() + 8) as u32;
            // the data offset: trun's first field after its count; moof(8) traf(8) tfhd(16) trun header(12) count(4)
            let at = 8 + 8 + 16 + 12 + 4;
            moof[at..at + 4].copy_from_slice(&off.to_be_bytes());
            let data: Vec<u8> = sizes
                .iter()
                .enumerate()
                .flat_map(|(i, s)| vec![fill + i as u8; *s as usize])
                .collect();
            cat(&[moof, bx(b"mdat", &data)])
        };
        cat(&[
            ftyp,
            moov,
            frag(&[5, 7, 3], true, true, 10),
            frag(&[4, 6], false, false, 20),
        ])
    }

    fn check_defragmented(out: &[u8]) {
        // read the new file back
        let top = boxes(&out, 0, out.len()).unwrap();
        assert_eq!(
            top.iter().map(|x| x.kind).collect::<Vec<_>>(),
            vec![*b"ftyp", *b"moov", *b"mdat"]
        );
        let moov = find(&top, b"moov").unwrap();
        assert!(child(&out, moov, b"mvex").is_none());
        let stbl = child(
            &out,
            child(
                &out,
                child(&out, child(&out, moov, b"trak").unwrap(), b"mdia").unwrap(),
                b"minf",
            )
            .unwrap(),
            b"stbl",
        )
        .unwrap();
        let stsz = child(&out, stbl, b"stsz").unwrap();
        let co64 = child(&out, stbl, b"co64").unwrap();
        let stss = child(&out, stbl, b"stss").unwrap();
        let sizes: Vec<u32> = (0..5)
            .map(|i| u32_at(&out, stsz.body + 12 + 4 * i).unwrap())
            .collect();
        assert_eq!(sizes, vec![5, 7, 3, 4, 6]);
        let fills = [10u8, 11, 12, 20, 21];
        for i in 0..5 {
            let o = u64_at(&out, co64.body + 8 + 8 * i).unwrap() as usize;
            assert!(
                out[o..o + sizes[i] as usize].iter().all(|b| *b == fills[i]),
                "sample {i}"
            );
        }
        // sync: sample 1 only (the first fragment's first-sample flags; trex's default 0x10000 is non-sync, as is
        // fragment two's first)
        assert_eq!(u32_at(&out, stss.body + 4), Some(1));
        assert_eq!(u32_at(&out, stss.body + 8), Some(1));
        // durations: trex default 1001 x 5, mdhd's in the track's scale, mvhd's in the movie's (1000 / 30000)
        let mdhd = child(
            &out,
            child(&out, child(&out, moov, b"trak").unwrap(), b"mdia").unwrap(),
            b"mdhd",
        )
        .unwrap();
        assert_eq!(u32_at(&out, mdhd.body + 16), Some(5005));
        let mvhd = child(&out, moov, b"mvhd").unwrap();
        assert_eq!(u32_at(&out, mvhd.body + 16), Some(166));
        assert!(child(&out, stbl, b"ctts").is_some());
        // a progressive file is left alone
        assert!(defragment(&out).is_none());
    }
}
