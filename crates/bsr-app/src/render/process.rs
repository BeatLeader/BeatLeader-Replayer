//! A render process of the app's own: its progress lines and its fatal error as they come, until it ends.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};

use super::Progress;
use crate::background::Task;

/// Below normal: the app's own window stays smooth while a video renders.
#[cfg(windows)]
const RENDER_PRIORITY: u32 = 0x0000_4000;
#[cfg(target_os = "linux")]
const RENDER_NICENESS: i32 = 10;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub(super) enum News {
    Progress(Progress),
    Error(String),
}

pub(super) struct RenderProcess {
    child: Child,
    news: Receiver<News>,
    /// Read the pipes until they close.
    _readers: [Task<()>; 2],
}

impl RenderProcess {
    pub(super) fn spawn(arguments: &[String]) -> Result<RenderProcess, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut command = Command::new(exe);
        command
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NO_WINDOW | RENDER_PRIORITY);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::process::CommandExt;
            // SAFETY: nice is async-signal-safe
            unsafe {
                command.pre_exec(|| {
                    libc::nice(RENDER_NICENESS);
                    Ok(())
                });
            }
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("the render could not start ({e})"))?;
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the render's output is not piped".into());
        };
        let (sender, news) = channel();
        Ok(RenderProcess {
            child,
            news,
            _readers: [
                read_lines(stdout, sender.clone(), |line| {
                    Progress::parse(line).map(News::Progress)
                }),
                read_lines(stderr, sender, |line| error_line(line).map(News::Error)),
            ],
        })
    }

    /// The news since the last call, and the exit status once the process ended and its output is read to the end.
    pub(super) fn poll(&mut self) -> (Vec<News>, Option<ExitStatus>) {
        let mut news = Vec::new();
        let read_to_end = loop {
            match self.news.try_recv() {
                Ok(item) => news.push(item),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        let exit = read_to_end
            .then(|| self.child.try_wait().ok().flatten())
            .flatten();
        (news, exit)
    }

    pub(super) fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// main.rs's fatal error, or a panic.
fn error_line(line: &str) -> Option<String> {
    let line = line.trim();
    line.strip_prefix("bsr-app: ")
        .or_else(|| line.contains("panicked").then_some(line))
        .map(str::to_owned)
}

/// The stream's lines that `parse` takes, until it closes: read to the end whatever their bytes, so the process never
/// waits on a full pipe.
fn read_lines(
    stream: impl Read + Send + 'static,
    sender: Sender<News>,
    parse: fn(&str) -> Option<News>,
) -> Task<()> {
    Task::spawn(move || {
        for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
            if let Some(news) = parse(&String::from_utf8_lossy(&line)) {
                if sender.send(news).is_err() {
                    break;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_fatal_lines_and_panics() {
        assert_eq!(
            error_line("bsr-app: the replay did not load\r\n"),
            Some("the replay did not load".to_owned())
        );
        assert_eq!(
            error_line("thread 'main' panicked at src/main.rs:1:1:"),
            Some("thread 'main' panicked at src/main.rs:1:1:".to_owned())
        );
        assert_eq!(error_line("wgpu: adapter info"), None);
    }
}
