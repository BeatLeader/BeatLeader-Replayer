use std::sync::mpsc::{Receiver, SyncSender};
use std::time::Instant;

use super::container::mp4::FragmentIndex;
use super::decode::{next_seek, send_frame, Event, Fragments, Seek, Segment};
use super::STATS;

pub enum Stream {
    Data(Vec<u8>),
    Done {
        from: &'static str,
        status: Option<u16>,
        ms: f64,
        bytes: usize,
    },
    /// `refusal`: an HTTP error's body text, or "HTTP <n>".
    Failed {
        status: Option<u16>,
        message: String,
        refusal: Option<String>,
    },
}

pub trait RangeOpener: Send {
    fn open(&self, from: u64) -> Receiver<Stream>;
}

pub type Opener = Box<dyn RangeOpener>;

/// A seek this far past the download makes a range request from its fragment's sidx subsegment, as a <video> does.
const RANGE_AHEAD: u64 = 2 << 20;

/// A far seek's range request.
struct RangeRequest {
    news: Receiver<Stream>,
    bytes: Vec<u8>,
    index: FragmentIndex,
    started: Instant,
}

/// A download decoded as it arrives (BeatLeader's YouTube proxy serves fragmented MP4s, which Media Foundation's MP4
/// source does not read): fragments indexed as their bytes come, each decoded as a segment of its own with its frames
/// moved onto the video's timeline; a seek opens the fragment holding its target once its bytes are in. A file that is
/// not fragmented decodes whole once it is in.
pub(crate) fn decode_stream<F: Fragments>(
    downloads: Receiver<Stream>,
    opener: Option<crate::Opener>,
    commands: Receiver<Seek>,
    events: &SyncSender<Event>,
    decoder: &mut F,
) {
    let (mut buffer, mut index, mut done) = (Vec::<u8>::new(), FragmentIndex::default(), false);
    let mut generation = 0u32;
    let mut target: Option<f64> = None;
    // fragments go by time: the next one is the one after `next_at` (s)
    let mut next_at = 0.0f64;
    let (mut ended, mut opened) = (false, false);
    let mut range: Option<RangeRequest> = None;
    // the fragment being read: its start (s), its segment
    let mut current: Option<(f64, F::Segment)> = None;
    let mut skip: Option<f64> = None;
    loop {
        // the download's news (waiting for bytes when nothing can decode)
        let waiting = current.is_none() && !done && range.is_none();
        let mut first = true;
        loop {
            let news = if waiting && first {
                downloads
                    .recv_timeout(std::time::Duration::from_millis(5))
                    .ok()
            } else {
                downloads.try_recv().ok()
            };
            first = false;
            match news {
                Some(Stream::Data(data)) => buffer.extend_from_slice(&data),
                Some(Stream::Done {
                    from,
                    status,
                    ms,
                    bytes,
                }) => {
                    done = true;
                    let _ = events.send(Event::Downloaded((from, status, ms, bytes)));
                }
                Some(Stream::Failed {
                    status,
                    message,
                    refusal,
                }) => {
                    let why = match status {
                        Some(404) => "the proxy has no such video".to_owned(),
                        Some(s) if !(200..300).contains(&s) => format!("HTTP {s} ({message})"),
                        _ => message,
                    };
                    let _ = events.send(match refusal {
                        Some(refusal) => Event::Refused(refusal),
                        None => Event::Failed(why),
                    });
                    return;
                }
                None => break,
            }
        }
        if let Err(e) = index.feed(&buffer) {
            let _ = events.send(Event::Failed(format!("the video cannot be read ({e})")));
            return;
        }
        // the range's news; dropped once the download reached its bytes, or on its failure
        if let Some(request) = &mut range {
            let mut give_up = false;
            while let Ok(news) = request.news.try_recv() {
                match news {
                    Stream::Data(data) => request.bytes.extend_from_slice(&data),
                    Stream::Done { .. } => {}
                    Stream::Failed { message, .. } => {
                        eprintln!(
                            "video: the range request failed ({message}): waiting for the download"
                        );
                        give_up = true;
                        break;
                    }
                }
            }
            if !give_up && request.index.feed(&request.bytes).is_err() {
                give_up = true;
            }
            if give_up
                || buffer.len() as u64 >= request.index.buffer_offset + request.bytes.len() as u64
            {
                range = None;
            }
        }
        if index.progressive {
            if !done {
                if next_seek(&commands).is_err() {
                    return;
                }
                continue;
            }
            decoder.whole(std::mem::take(&mut buffer), commands, events);
            return;
        }
        // the seeks
        let queued = if ended && current.is_none() && done {
            commands.recv().map(Some).map_err(|_| ())
        } else {
            next_seek(&commands)
        };
        let Ok(mut seek) = queued else {
            return;
        };
        while let Some(Seek {
            time,
            generation: seek_generation,
        }) = seek
        {
            generation = seek_generation;
            target = Some(time);
            current = None;
            ended = false;
            let Ok(next) = next_seek(&commands) else {
                return;
            };
            seek = next;
        }
        if let (Some(t), Some(opener)) = (target, opener.as_ref()) {
            let have = index.fragments.iter().any(|f| t < f.end)
                || range.as_ref().is_some_and(|r| {
                    r.index
                        .fragments
                        .iter()
                        .any(|f| t >= f.start - 1e-3 && t < f.end)
                });
            if !have && !done {
                if let Some(offset) = index
                    .subsegments
                    .iter()
                    .find(|s| t < s.end)
                    .or(index.subsegments.last())
                    .map(|s| s.offset)
                {
                    let coming = range.as_ref().is_some_and(|r| {
                        offset >= r.index.buffer_offset
                            && offset <= r.index.buffer_offset + r.bytes.len() as u64 + RANGE_AHEAD
                    });
                    if offset > buffer.len() as u64 + RANGE_AHEAD && !coming {
                        println!(
                            "{}",
                            serde_json::json!({"event": "videoRange", "t": t, "from": offset, "downloaded": buffer.len()})
                        );
                        range = Some(RangeRequest {
                            news: opener.open(offset),
                            bytes: Vec::new(),
                            index: index.for_range(offset),
                            started: Instant::now(),
                        });
                    }
                }
            }
        }
        // the fragment holding the seek's target, else the next one by time (the download's or the range's)
        if current.is_none() {
            let in_range = |t: f64, by_end: bool| {
                range.as_ref().and_then(|r| {
                    r.index.fragments.iter().position(|f| {
                        if by_end {
                            f.end > t + 1e-4
                        } else {
                            t >= f.start - 1e-3 && t < f.end
                        }
                    })
                })
            };
            let pick: Option<(bool, usize)> = match target {
                Some(t) => index
                    .fragments
                    .iter()
                    .position(|f| t < f.end)
                    .map(|k| (false, k))
                    .or_else(|| in_range(t, false).map(|k| (true, k)))
                    .or_else(|| {
                        (done && !index.fragments.is_empty())
                            .then(|| (false, index.fragments.len() - 1))
                    }),
                None => index
                    .fragments
                    .iter()
                    .position(|f| f.end > next_at + 1e-4)
                    .map(|k| (false, k))
                    .or_else(|| in_range(next_at, true).map(|k| (true, k))),
            };
            let Some((from_range, k)) = pick else {
                if done
                    && target.is_none()
                    && index
                        .fragments
                        .last()
                        .is_none_or(|f| next_at >= f.end - 1e-4)
                    && !ended
                {
                    ended = true;
                    if events.send(Event::End { generation }).is_err() {
                        return;
                    }
                }
                continue;
            };
            let setup_started = Instant::now();
            let opening = match (&range, from_range) {
                (Some(request), true) => {
                    if request.index.fragments.len() == 1 && k == 0 {
                        println!(
                            "{}",
                            serde_json::json!({"event": "videoRangeFirst", "ms": (request.started.elapsed().as_secs_f64() * 10000.0).round() / 10.0, "start": request.index.fragments[0].start})
                        );
                    }
                    decoder.open(&request.index, &buffer, &request.bytes, k)
                }
                _ => decoder.open(&index, &buffer, &buffer, k),
            };
            let mut segment = match opening {
                Ok(segment) => segment,
                Err(e) => {
                    let _ = events.send(Event::Failed(e));
                    return;
                }
            };
            let fragment = match (&range, from_range) {
                (Some(request), true) => &request.index.fragments[k],
                _ => &index.fragments[k],
            };
            let (fragment_start, fragment_end) = (fragment.start, fragment.end);
            STATS.fragment_setup.add(setup_started.elapsed());
            if !opened {
                opened = true;
                let duration = if index.duration > 0.0 {
                    index.duration
                } else {
                    index.fragments.last().map_or(0.0, |f| f.end)
                };
                let (width, height) = segment.size();
                if events
                    .send(Event::Opened {
                        width,
                        height,
                        duration,
                        hardware: segment.hardware(),
                    })
                    .is_err()
                {
                    return;
                }
            }
            if let Some(t) = target.take() {
                segment.seek(t - fragment_start);
                skip = Some(t - fragment_start);
            }
            current = Some((fragment_start, segment));
            next_at = fragment_end;
        }
        let Some((start, segment)) = &mut current else {
            continue;
        };
        let start = *start;
        match segment.next(&mut skip) {
            Ok(Some(mut frame)) => {
                frame.ts += start;
                match send_frame(events, &commands, Event::Frame { generation, frame }) {
                    Err(()) => return,
                    Ok(Some(Seek {
                        time,
                        generation: seek_generation,
                    })) => {
                        generation = seek_generation;
                        target = Some(time);
                        current = None;
                        ended = false;
                    }
                    Ok(None) => {}
                }
            }
            // this fragment's end: on to the next
            Ok(None) => current = None,
            Err(e) => {
                let _ = events.send(Event::Failed(e));
                return;
            }
        }
    }
}
