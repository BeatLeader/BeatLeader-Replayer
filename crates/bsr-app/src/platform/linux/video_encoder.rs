use std::io::{ErrorKind, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::platform::EncoderSpec;
use crate::render::{CodecSupport, VideoCodec};

pub(crate) const NO_VIDEO_ENCODER: Option<&str> = None;

const FFMPEG: &str = "ffmpeg";
const OS_RELEASE: &str = "/etc/os-release";
const INSTALL_COMMANDS: [(&str, &str); 4] = [
    ("debian", "sudo apt install ffmpeg"),
    ("ubuntu", "sudo apt install ffmpeg"),
    ("fedora", "sudo dnf install ffmpeg-free"),
    ("arch", "sudo pacman -S ffmpeg"),
];
const MIX_FD: i32 = 3;
const MIX_INPUT: &str = "pipe:3";
/// FFmpeg reads 5 s of an input before it opens the next one: the mix's would wait on frames stuck in a full pipe.
const UNPROBED: &str = "-probesize 32 -analyzeduration 0";
const AAC_BITRATE: &str = "192k";
const SVT_AV1_ERRORS_ONLY: (&str, &str) = ("SVT_LOG", "1");
const PROBE_SIZE: (u32, u32) = (1920, 1080);
const PROBE_FPS: u32 = 60;
const PROBE_BITRATE: u32 = 8_000_000;
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(5);
const ERRORS_KEPT: usize = 4096;
const ERROR_LINES_SKIPPED: [&str; 1] = ["Conversion failed!"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Api {
    Nvenc,
    Vaapi,
    Software,
}

struct Candidate {
    encoder: &'static str,
    api: Api,
    options: &'static str,
}

const H264: &[Candidate] = &[
    Candidate {
        encoder: "h264_nvenc",
        api: Api::Nvenc,
        options: "-profile:v high",
    },
    Candidate {
        encoder: "h264_vaapi",
        api: Api::Vaapi,
        options: "-profile:v high",
    },
    Candidate {
        encoder: "libx264",
        api: Api::Software,
        options: "-preset medium",
    },
    Candidate {
        encoder: "libopenh264",
        api: Api::Software,
        options: "",
    },
];

const HEVC: &[Candidate] = &[
    Candidate {
        encoder: "hevc_nvenc",
        api: Api::Nvenc,
        options: "-profile:v main",
    },
    Candidate {
        encoder: "hevc_vaapi",
        api: Api::Vaapi,
        options: "-profile:v main",
    },
    Candidate {
        encoder: "libx265",
        api: Api::Software,
        options: "-preset fast -x265-params log-level=error",
    },
];

const AV1: &[Candidate] = &[
    Candidate {
        encoder: "av1_nvenc",
        api: Api::Nvenc,
        options: "",
    },
    Candidate {
        encoder: "av1_vaapi",
        api: Api::Vaapi,
        options: "",
    },
    Candidate {
        encoder: "libsvtav1",
        api: Api::Software,
        options: "-preset 8",
    },
];

struct Way {
    candidate: &'static Candidate,
    vaapi_node: Option<String>,
}

impl Way {
    fn hardware(&self) -> bool {
        self.candidate.api != Api::Software
    }
}

enum Failure {
    NoFfmpeg,
    Failed(String),
}

/// H.264, HEVC or AV1 + AAC into an MP4 by the system's `ffmpeg`, fed the frames on its stdin and the mix on fd 3: the
/// GPU's encoder (NVENC, VA-API) where one opens, else a software one.
pub(crate) struct VideoEncoder {
    child: Child,
    frames: Option<ChildStdin>,
    mix: MixWriter,
    errors: Option<JoinHandle<String>>,
    pub(crate) hardware: bool,
}

/// FFmpeg reads whichever input its muxer wants next (only frames while x264 fills its lookahead): the mix queues on a
/// thread of its own, so frames never wait behind it.
struct MixWriter {
    chunks: Option<Sender<Vec<u8>>>,
    thread: Option<JoinHandle<()>>,
}

impl MixWriter {
    fn start(mut pipe: PipeWriter) -> std::io::Result<MixWriter> {
        let (chunks, queued) = channel::<Vec<u8>>();
        let thread = std::thread::Builder::new()
            .name("ffmpeg mix".into())
            .spawn(move || {
                for chunk in queued {
                    if pipe.write_all(&chunk).is_err() {
                        break;
                    }
                }
            })?;
        Ok(MixWriter {
            chunks: Some(chunks),
            thread: Some(thread),
        })
    }

    /// False once the pipe broke.
    fn send(&self, chunk: Vec<u8>) -> bool {
        self.chunks
            .as_ref()
            .is_some_and(|chunks| chunks.send(chunk).is_ok())
    }

    /// The pipe closes once what is queued is written.
    fn end(&mut self) {
        drop(self.chunks.take());
    }

    fn join(&mut self) {
        self.end();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl VideoEncoder {
    pub(crate) fn create(spec: &EncoderSpec) -> Result<VideoEncoder, String> {
        let mut failed = None;
        for way in ways(spec.codec) {
            match encoder_opens(spec, &way) {
                Ok(()) => return Self::start(spec, &way),
                Err(Failure::NoFfmpeg) => return Err(no_codecs_found().into()),
                Err(Failure::Failed(e)) => failed = Some(e),
            }
        }
        Err(format!(
            "FFmpeg encodes no {} here ({})",
            spec.codec.label(),
            failed.unwrap_or_default()
        ))
    }

    fn start(spec: &EncoderSpec, way: &Way) -> Result<VideoEncoder, String> {
        let (mix_read, mix) = std::io::pipe().map_err(|e| format!("the mix's pipe: {e}"))?;
        let mut command = ffmpeg(&arguments(spec, way, true));
        command.arg(&spec.path);
        let (mut child, errors) = spawn(command, Some(mix_read.into())).map_err(|f| match f {
            Failure::NoFfmpeg => no_codecs_found().to_owned(),
            Failure::Failed(e) => e,
        })?;
        let mix = match MixWriter::start(mix) {
            Ok(mix) => mix,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("the mix's writer: {e}"));
            }
        };
        Ok(VideoEncoder {
            frames: child.stdin.take(),
            child,
            mix,
            errors: Some(errors),
            hardware: way.hardware(),
        })
    }

    /// Frame `index` as NV12 (the luma rows, then the interleaved chroma rows), frames in order.
    pub(crate) fn video(&mut self, nv12: &[u8], _index: u64) -> Result<(), String> {
        let written = match self.frames.as_mut() {
            Some(frames) => frames.write_all(nv12),
            None => Err(ErrorKind::BrokenPipe.into()),
        };
        written.map_err(|e| self.stopped(&e))
    }

    /// Interleaved 16-bit samples, the mix in order from its sample frame 0.
    pub(crate) fn audio(&mut self, pcm: &[i16], _first: u64) -> Result<(), String> {
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        match self.mix.send(bytes) {
            true => Ok(()),
            false => Err(self.stopped(&ErrorKind::BrokenPipe.into())),
        }
    }

    pub(crate) fn finish(mut self) -> Result<(), String> {
        drop(self.frames.take());
        self.mix.join();
        let status = self.child.wait();
        let errors = self.take_errors();
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => Err(ffmpeg_error(&errors, status)),
            Err(e) => Err(format!("FFmpeg: {e}")),
        }
    }

    /// Ends without finishing the file.
    pub(crate) fn discard(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.mix.join();
        self.take_errors();
    }

    fn stopped(&mut self, error: &std::io::Error) -> String {
        drop(self.frames.take());
        self.mix.end();
        let status = wait_or_kill(&mut self.child, EXIT_TIMEOUT);
        self.mix.join();
        match status {
            Some(status) => ffmpeg_error(&self.take_errors(), status),
            None => format!("FFmpeg: {error}"),
        }
    }

    fn take_errors(&mut self) -> String {
        self.errors
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default()
    }
}

pub(crate) fn no_codecs_found() -> &'static str {
    static TEXT: OnceLock<String> = OnceLock::new();
    TEXT.get_or_init(|| {
        let os_release = std::fs::read_to_string(OS_RELEASE).unwrap_or_default();
        match install_command(&os_release) {
            Some(command) => format!("Rendering videos needs FFmpeg: install it with {command}"),
            None => "Rendering videos needs FFmpeg: install your system's ffmpeg package.".into(),
        }
    })
}

fn install_command(os_release: &str) -> Option<&'static str> {
    let value = |key: &str| {
        os_release
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches(['"', '\'']))
            .unwrap_or_default()
    };
    let (id, like) = (value("ID"), value("ID_LIKE"));
    std::iter::once(id)
        .chain(like.split_whitespace())
        .find_map(|system| {
            INSTALL_COMMANDS
                .iter()
                .find(|(name, _)| *name == system)
                .map(|(_, command)| *command)
        })
}

/// Each codec whose encoder opens as a render's does (1080p60).
pub(crate) fn probe_video_codecs() -> Vec<CodecSupport> {
    let mut found = Vec::new();
    for codec in VideoCodec::ALL {
        let spec = EncoderSpec {
            path: PathBuf::new(),
            width: PROBE_SIZE.0,
            height: PROBE_SIZE.1,
            fps: PROBE_FPS,
            bitrate: PROBE_BITRATE,
            codec,
            audio_rate: 48_000,
            channels: 2,
        };
        for way in ways(codec) {
            match encoder_opens(&spec, &way) {
                Ok(()) => {
                    found.push(CodecSupport {
                        codec,
                        hardware: way.hardware(),
                    });
                    break;
                }
                Err(Failure::NoFfmpeg) => return Vec::new(),
                Err(Failure::Failed(_)) => {}
            }
        }
    }
    found
}

fn ways(codec: VideoCodec) -> Vec<Way> {
    let candidates = match codec {
        VideoCodec::H264 => H264,
        VideoCodec::Hevc => HEVC,
        VideoCodec::Av1 => AV1,
    };
    let nodes = render_nodes();
    candidates
        .iter()
        .flat_map(|candidate| match candidate.api {
            Api::Vaapi => nodes
                .iter()
                .map(|node| Way {
                    candidate,
                    vaapi_node: Some(node.clone()),
                })
                .collect(),
            _ => vec![Way {
                candidate,
                vaapi_node: None,
            }],
        })
        .collect()
}

fn render_nodes() -> Vec<String> {
    let mut nodes: Vec<String> = std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("renderD"))
        .map(|entry| entry.path().to_string_lossy().into_owned())
        .collect();
    nodes.sort();
    nodes
}

fn arguments(spec: &EncoderSpec, way: &Way, to_file: bool) -> Vec<String> {
    let mut a = Vec::new();
    let mut add = |switches: &str| a.extend(switches.split_whitespace().map(str::to_owned));
    add("-hide_banner -nostdin -loglevel error -y");
    if let Some(node) = &way.vaapi_node {
        add(&format!("-vaapi_device {node}"));
    }
    add(&format!(
        "{UNPROBED} -f rawvideo -pix_fmt nv12 -video_size {}x{} -framerate {} -i pipe:0",
        spec.width, spec.height, spec.fps
    ));
    if to_file {
        add(&format!(
            "{UNPROBED} -f s16le -ar {} -ac {} -i {MIX_INPUT}",
            spec.audio_rate, spec.channels
        ));
    }
    if way.candidate.api == Api::Vaapi {
        add("-vf format=nv12,hwupload");
    }
    add(&format!("-c:v {}", way.candidate.encoder));
    if way.candidate.api == Api::Nvenc {
        add("-rc vbr");
    }
    add(way.candidate.options);
    add(&format!("-b:v {}", spec.bitrate));
    add("-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv");
    if spec.codec == VideoCodec::Hevc {
        add("-tag:v hvc1");
    }
    if to_file {
        add(&format!("-c:a aac -b:a {AAC_BITRATE} -f mp4"));
    } else {
        add("-f null -");
    }
    a
}

fn ffmpeg(arguments: &[String]) -> Command {
    let mut command = Command::new(FFMPEG);
    command
        .args(arguments)
        .env(SVT_AV1_ERRORS_ONLY.0, SVT_AV1_ERRORS_ONLY.1);
    command
}

fn spawn(
    mut command: Command,
    mix: Option<OwnedFd>,
) -> Result<(Child, JoinHandle<String>), Failure> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mix_fd = mix.as_ref().map(AsRawFd::as_raw_fd);
    // SAFETY: only async-signal-safe calls between fork and exec
    unsafe {
        command.pre_exec(move || {
            if let Some(fd) = mix_fd {
                // dup2 onto the same number would keep FD_CLOEXEC
                let copy = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, MIX_FD + 1);
                if copy < 0 || libc::dup2(copy, MIX_FD) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            // sent when the spawning thread ends (the encoder's), not the process
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|e| match e.kind() {
        ErrorKind::NotFound => Failure::NoFfmpeg,
        _ => Failure::Failed(format!("FFmpeg: {e}")),
    })?;
    drop(mix);
    let stderr = child.stderr.take();
    let reader = std::thread::Builder::new()
        .name("ffmpeg errors".into())
        .spawn(move || read_tail(stderr));
    match reader {
        Ok(reader) => Ok((child, reader)),
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            Err(Failure::Failed(format!("FFmpeg's errors: {e}")))
        }
    }
}

fn encoder_opens(spec: &EncoderSpec, way: &Way) -> Result<(), Failure> {
    let (mut child, errors) = spawn(ffmpeg(&arguments(spec, way, false)), None)?;
    let luma = (spec.width * spec.height) as usize;
    let mut frame = vec![16u8; luma + luma / 2];
    frame[luma..].fill(128);
    let status = std::thread::scope(|scope| {
        if let Some(mut stdin) = child.stdin.take() {
            scope.spawn(move || {
                let _ = stdin.write_all(&frame);
            });
        }
        wait_or_kill(&mut child, PROBE_TIMEOUT)
    });
    let errors = errors.join().unwrap_or_default();
    match status {
        Some(status) if status.success() => Ok(()),
        Some(status) => Err(Failure::Failed(ffmpeg_error(&errors, status))),
        None => Err(Failure::Failed(format!(
            "{} did not open in {} s",
            way.candidate.encoder,
            PROBE_TIMEOUT.as_secs()
        ))),
    }
}

fn wait_or_kill(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let since = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if since.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn read_tail(stream: Option<impl Read>) -> String {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 4096];
    if let Some(mut stream) = stream {
        while let Ok(n) = stream.read(&mut chunk) {
            if n == 0 {
                break;
            }
            kept.extend_from_slice(&chunk[..n]);
            let over = kept.len().saturating_sub(ERRORS_KEPT);
            kept.drain(..over);
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// FFmpeg's first error line, without its "[encoder @ 0x…] " prefix.
fn ffmpeg_error(errors: &str, status: ExitStatus) -> String {
    let line = errors
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !ERROR_LINES_SKIPPED.contains(&line))
        .map(
            |line| match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
                Some((_, message)) => message,
                None => line,
            },
        );
    match line {
        Some(line) => format!("FFmpeg: {line}"),
        None => format!("FFmpeg ended ({status})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn errors_are_the_first_line_without_its_context() {
        let errors = "[h264_nvenc @ 0x55d0] Cannot load libcuda.so.1\nError initializing output stream 0:0 -- \
                      Error while opening encoder\nConversion failed!\n";
        assert_eq!(
            ffmpeg_error(errors, ExitStatus::from_raw(256)),
            "FFmpeg: Cannot load libcuda.so.1"
        );
        assert_eq!(
            ffmpeg_error("Conversion failed!\n", ExitStatus::from_raw(256)),
            "FFmpeg ended (exit status: 1)"
        );
    }

    #[test]
    fn the_hint_names_the_package_managers_command() {
        let mint = "NAME=\"Linux Mint\"\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n";
        assert_eq!(install_command(mint), Some("sudo apt install ffmpeg"));
        let fedora = "ID=fedora\nVERSION_ID=41\n";
        assert_eq!(
            install_command(fedora),
            Some("sudo dnf install ffmpeg-free")
        );
        assert_eq!(
            install_command("ID=manjaro\nID_LIKE=arch\n"),
            Some("sudo pacman -S ffmpeg")
        );
        assert_eq!(install_command("ID=nixos\n"), None);
        assert_eq!(install_command(""), None);
    }

    #[test]
    fn a_file_takes_the_mix_and_vaapi_uploads_the_frames() {
        let spec = EncoderSpec {
            path: PathBuf::from("a.mp4.part"),
            width: 1280,
            height: 720,
            fps: 30,
            bitrate: 5_000_000,
            codec: VideoCodec::Hevc,
            audio_rate: 48_000,
            channels: 2,
        };
        let way = Way {
            candidate: &HEVC[1],
            vaapi_node: Some("/dev/dri/renderD128".into()),
        };
        let a = arguments(&spec, &way, true).join(" ");
        assert!(a.starts_with("-hide_banner -nostdin -loglevel error -y -vaapi_device /dev/dri/renderD128 -probesize 32 -analyzeduration 0 -f rawvideo"));
        assert!(a.contains(
            "-video_size 1280x720 -framerate 30 -i pipe:0 -probesize 32 -analyzeduration 0 -f s16le -ar 48000 -ac 2 -i pipe:3"
        ));
        assert!(a.contains("-vf format=nv12,hwupload -c:v hevc_vaapi -profile:v main -b:v 5000000"));
        assert!(a.ends_with("-tag:v hvc1 -c:a aac -b:a 192k -f mp4"));
        let probe = arguments(
            &spec,
            &Way {
                candidate: &H264[0],
                vaapi_node: None,
            },
            false,
        )
        .join(" ");
        assert!(probe.contains("-c:v h264_nvenc -rc vbr -profile:v high"));
        assert!(!probe.contains("pipe:3"));
        assert!(probe.ends_with("-f null -"));
    }
}
