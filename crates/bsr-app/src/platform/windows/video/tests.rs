use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, sync_channel, Receiver};
use std::time::{Duration, Instant};

use super::reader::{Reader, ReaderSource};
use super::VideoDecoder;
use crate::video::decode::{Command, Container, Event};
use crate::video::stream::decode_stream;
use crate::video::{FORCE_BGRA, STATS};

enum TestInput {
    File(PathBuf),
    Memory(Vec<u8>),
    Stream(Receiver<crate::net::Stream>),
}

fn test_video() -> PathBuf {
    PathBuf::from(std::env::var("BSR_TEST_VIDEO").expect("BSR_TEST_VIDEO names an MP4"))
}

fn decode_with(
    hardware: bool,
    input: TestInput,
    commands: Receiver<Command>,
    events: std::sync::mpsc::SyncSender<Event>,
) {
    let streaming = matches!(input, TestInput::Stream(_));
    let mut decoder = match VideoDecoder::start_with_modes(&[hardware], streaming) {
        Ok(decoder) => decoder,
        Err(why) => {
            let _ = events.send(Event::Failed(why));
            return;
        }
    };
    match input {
        TestInput::File(path) => decoder.decode_file(&path, commands, &events),
        TestInput::Memory(bytes) => decoder.decode_memory(bytes, Container::Mp4, commands, &events),
        TestInput::Stream(downloads) => {
            decode_stream(downloads, None, commands, &events, &mut decoder)
        }
    }
    decoder.finish();
}

/// `BSR_TEST_VIDEO=<mp4> cargo test --release -p bsr-app -- --ignored decodes`: each decoder mode (hardware /
/// software) on each kind of input: the open, the first frames, a seek's landing.
#[test]
#[ignore]
fn decodes_a_file() {
    let path = test_video();
    for hardware in [true, false] {
        for kind in ["file", "bytes", "remux", "stream"] {
            let input = match kind {
                "file" => TestInput::File(path.clone()),
                "bytes" => TestInput::Memory(std::fs::read(&path).unwrap()),
                // ~4.3 MB/s, a typical link to the proxy
                "stream" => {
                    let raw = std::fs::read(&path).unwrap();
                    let (sender, downloads) = channel();
                    std::thread::spawn(move || {
                        for chunk in raw.chunks(256 << 10) {
                            if sender
                                .send(crate::net::Stream::Data(chunk.to_vec()))
                                .is_err()
                            {
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(60));
                        }
                        let _ = sender.send(crate::net::Stream::Done {
                            from: "test",
                            status: Some(200),
                            ms: 0.0,
                            bytes: raw.len(),
                        });
                    });
                    TestInput::Stream(downloads)
                }
                _ => {
                    let raw = std::fs::read(&path).unwrap();
                    let started = Instant::now();
                    let out =
                        crate::video::container::mp4::defragment(&raw).expect("a fragmented MP4");
                    println!(
                        "defragment: {} -> {} bytes in {:?}",
                        raw.len(),
                        out.len(),
                        started.elapsed()
                    );
                    TestInput::Memory(out)
                }
            };
            let (commands, command_receiver) = channel();
            let (event_sender, events) = sync_channel(8);
            let started = Instant::now();
            std::thread::spawn(move || {
                decode_with(hardware, input, command_receiver, event_sender)
            });
            let mut log = Vec::new();
            let mut frames = 0;
            let mut seeked = false;
            while started.elapsed() < Duration::from_secs(15) {
                match events.recv_timeout(Duration::from_millis(100)) {
                    Ok(Event::Opened {
                        width,
                        height,
                        duration,
                        hardware,
                    }) => log.push(format!(
                        "opened {width}x{height} {duration:.2} s hw {hardware} at {:?}",
                        started.elapsed()
                    )),
                    Ok(Event::Frame { generation, frame }) => {
                        frames += 1;
                        if frames <= 2 || generation == 1 {
                            log.push(format!(
                                "frame gen {generation} ts {:.3} dur {:.3} px0 {:?} at {:?}",
                                frame.ts,
                                frame.dur,
                                &frame.rgba[..4],
                                started.elapsed()
                            ));
                        }
                        if generation == 1 {
                            break;
                        }
                        if frames == 3 && !seeked {
                            seeked = true;
                            let _ = commands.send(Command::Seek {
                                time: 60.0,
                                generation: 1,
                            });
                        }
                    }
                    Ok(Event::End { generation }) => log.push(format!("end gen {generation}")),
                    Ok(Event::Downloaded(..)) => {
                        log.push(format!("downloaded at {:?}", started.elapsed()))
                    }
                    Ok(Event::Failed(e) | Event::Refused(e)) => {
                        log.push(format!("failed: {e}"));
                        break;
                    }
                    Err(_) => {}
                }
            }
            let _ = commands.send(Command::Stop);
            println!(
                "hw {hardware} bytes {kind}: {} frames in {:?}: {}",
                frames,
                started.elapsed(),
                log.join(" | ")
            );
        }
    }
}

/// `BSR_TEST_VIDEO=<mp4> cargo test --release -p bsr-app -- --ignored orders`: the RGBA output (ABGR32) and RGB32
/// swapped give the same frames, hardware and software.
#[test]
#[ignore]
fn orders_agree() {
    use windows::Win32::Media::MediaFoundation::{MFStartup, MFSTARTUP_NOSOCKET, MF_VERSION};
    let raw = std::fs::read(test_video()).unwrap();
    let bytes = crate::video::container::mp4::defragment(&raw).unwrap_or(raw);
    // SAFETY: COM and Media Foundation for this test thread
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
        MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).unwrap();
    }
    for hardware in [true, false] {
        let mut got = Vec::new();
        for force in [false, true] {
            FORCE_BGRA.store(force, Relaxed);
            let source = ReaderSource::Memory(&bytes, Container::Mp4);
            // SAFETY: Media Foundation started above
            let reader = unsafe { Reader::open(&source, hardware) }.expect("the reader opens");
            let mut skip = Some(10.0);
            let first = unsafe { reader.next(&mut skip) }.unwrap().expect("a frame");
            let (copy_before, frames_before) = (STATS.copy.get(), STATS.frames.load(Relaxed));
            let mut kept = Vec::new();
            for _ in 0..60 {
                match unsafe { reader.next(&mut None) }.unwrap() {
                    // some frames alive at once, as in the element's queue
                    Some(frame) => {
                        kept.push(frame);
                        if kept.len() > 6 {
                            kept.remove(0);
                        }
                    }
                    None => break,
                }
            }
            let n = (STATS.frames.load(Relaxed) - frames_before).max(1);
            let copy_ms = (STATS.copy.get() - copy_before) as f64 / 1e6 / n as f64;
            let alpha = first.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).min();
            // the colour values' span: 16-235 or 0-255
            let rgb = first
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]]);
            let (lo, hi) = rgb.fold((255u8, 0u8), |(lo, hi), v| (lo.min(v), hi.max(v)));
            println!("hw {hardware} force_bgra {force}: rgba_out {} {}x{} first ts {:.3} alpha min {alpha:?} rgb {lo}..{hi} px0 {:?}; copy {copy_ms:.3} ms per frame over {n}", reader.rgba_out, reader.width, reader.height, first.ts, &first.rgba[..4]);
            got.push((reader.rgba_out, first.ts, first.rgba.clone()));
        }
        FORCE_BGRA.store(false, Relaxed);
        let (a, b) = (&got[0], &got[1]);
        let max = a.2.iter().zip(&b.2).map(|(x, y)| x.abs_diff(*y)).max();
        let differ = a.2.iter().zip(&b.2).filter(|(x, y)| x != y).count();
        println!(
            "hw {hardware}: rgba_out {} vs {}: same ts {}, {differ} bytes of {} differ (max {max:?})",
            a.0,
            b.0,
            a.1 == b.1,
            a.2.len()
        );
        assert_eq!(a.1, b.1);
        assert!(max.unwrap_or(0) <= 2, "the two orders give other pixels");
    }
}
