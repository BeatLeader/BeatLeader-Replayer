use std::path::PathBuf;
use std::process::ExitStatus;

use super::file_name::free_path;
use super::process::{News, RenderProcess};
use super::{part_path, ClipSpec, Progress, VideoCodec};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Status {
    Waiting,
    Loading,
    Rendering {
        /// Seconds of video done, of `total`.
        done: f64,
        total: f64,
        /// Video seconds per second.
        speed: f64,
    },
    Done,
    Failed(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub(crate) id: u64,
    pub(crate) title: String,
    /// The render process's arguments.
    arguments: Vec<String>,
    pub(crate) out: PathBuf,
    pub(crate) status: Status,
}

/// What a job is made of: the replay (as the command line names it) and the video's shape, or the clip's.
pub(crate) struct JobSpec {
    pub(crate) title: String,
    pub(crate) source: Vec<String>,
    pub(crate) folder: PathBuf,
    pub(crate) size: (u32, u32),
    pub(crate) fps: u32,
    pub(crate) bitrate: u32,
    pub(crate) codec: VideoCodec,
    /// A clip instead of the video; `size` is then the view's it is cut from.
    pub(crate) clip: Option<ClipSpec>,
    /// The app's own switches the render process repeats (settings file, data and cache folders).
    pub(crate) inherited: Vec<String>,
}

impl JobSpec {
    fn arguments(self, out: &std::path::Path) -> Vec<String> {
        let (width, height) = self.size;
        let mut arguments = vec![
            format!("--render={}", out.display()),
            format!("--size={width}x{height}"),
            format!("--render-fps={}", self.fps),
        ];
        match &self.clip {
            Some(clip) => arguments.extend(clip.arguments()),
            None => arguments.extend([
                format!("--render-bitrate={}", self.bitrate / 1000),
                format!("--render-codec={}", self.codec.id()),
            ]),
        }
        arguments.push("--new-instance".to_owned());
        arguments.extend(self.inherited);
        arguments.extend(self.source);
        arguments
    }
}

struct Running {
    id: u64,
    process: RenderProcess,
    error: Option<String>,
    done: bool,
}

/// What a finished job tells the user.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Done { title: String, out: PathBuf },
    Failed { title: String, error: String },
}

/// One render process at a time, in the order the jobs were added, while the queue runs.
#[derive(Default)]
pub(crate) struct RenderQueue {
    pub(crate) jobs: Vec<Job>,
    running: Option<Running>,
    pub(crate) active: bool,
    last_id: u64,
}

impl RenderQueue {
    /// The job's id and its file, numbered past files on disk and other jobs' files.
    pub(crate) fn add(&mut self, spec: JobSpec) -> (u64, PathBuf) {
        self.last_id += 1;
        let extension = spec.clip.map_or("mp4", |clip| clip.format.extension());
        let out = free_path(&spec.folder, &spec.title, extension, |path| {
            self.jobs.iter().any(|j| j.out == path)
        });
        self.jobs.push(Job {
            id: self.last_id,
            title: spec.title.clone(),
            arguments: spec.arguments(&out),
            out: out.clone(),
            status: Status::Waiting,
        });
        (self.last_id, out)
    }

    pub(crate) fn running_id(&self) -> Option<u64> {
        self.running.as_ref().map(|r| r.id)
    }

    /// Stops the running render; its job waits again.
    pub(crate) fn pause(&mut self) {
        self.active = false;
        if let Some(id) = self.stop_running() {
            self.set_status(id, Status::Waiting);
        }
    }

    /// A job leaves the queue; a running one is stopped first.
    pub(crate) fn remove(&mut self, id: u64) {
        if self.running_id() == Some(id) {
            self.stop_running();
        }
        self.jobs.retain(|j| j.id != id);
    }

    /// A failed job waits again.
    pub(crate) fn retry(&mut self, id: u64) {
        if let Some(job) = self.job_mut(id) {
            if matches!(job.status, Status::Failed(_)) {
                job.status = Status::Waiting;
            }
        }
    }

    pub(crate) fn clear_finished(&mut self) {
        self.jobs
            .retain(|j| !matches!(j.status, Status::Done | Status::Failed(_)));
    }

    /// Before the app quits: no render outlives it.
    pub(crate) fn shut_down(&mut self) {
        self.active = false;
        self.stop_running();
    }

    /// Ends the render process and removes its unfinished file.
    fn stop_running(&mut self) -> Option<u64> {
        let running = self.running.take()?;
        running.process.kill();
        self.remove_part(running.id);
        Some(running.id)
    }

    fn remove_part(&self, id: u64) {
        if let Some(job) = self.job(id) {
            let _ = std::fs::remove_file(part_path(&job.out));
        }
    }

    fn job(&self, id: u64) -> Option<&Job> {
        self.jobs.iter().find(|j| j.id == id)
    }

    fn job_mut(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }

    fn set_status(&mut self, id: u64, status: Status) {
        if let Some(job) = self.job_mut(id) {
            job.status = status;
        }
    }

    fn title(&self, id: u64) -> String {
        self.job(id).map_or_else(String::new, |j| j.title.clone())
    }

    /// Once per frame: the render process's news, and the next job once it ended.
    pub(crate) fn tick(&mut self) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        if let Some(outcome) = self.poll_running() {
            outcomes.push(outcome);
        }
        while self.active && self.running.is_none() {
            let Some(id) = self
                .jobs
                .iter()
                .find(|j| j.status == Status::Waiting)
                .map(|j| j.id)
            else {
                self.active = false;
                break;
            };
            if let Err(error) = self.spawn(id) {
                let title = self.title(id);
                self.set_status(id, Status::Failed(error.clone()));
                outcomes.push(Outcome::Failed { title, error });
            }
        }
        outcomes
    }

    fn spawn(&mut self, id: u64) -> Result<(), String> {
        let job = self.job(id).ok_or("no such job")?;
        if let Some(folder) = job.out.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let process = RenderProcess::spawn(&job.arguments)?;
        self.running = Some(Running {
            id,
            process,
            error: None,
            done: false,
        });
        self.set_status(id, Status::Loading);
        Ok(())
    }

    fn poll_running(&mut self) -> Option<Outcome> {
        let running = self.running.as_mut()?;
        let id = running.id;
        let (news, exit) = running.process.poll();
        let mut status = None;
        for news in news {
            match news {
                News::Error(text) | News::Progress(Progress::Failed { error: text }) => {
                    running.error = Some(text)
                }
                News::Progress(Progress::Loading) => status = Some(Status::Loading),
                News::Progress(Progress::Rendering {
                    done, total, speed, ..
                }) => {
                    status = Some(Status::Rendering {
                        done,
                        total,
                        speed: speed.unwrap_or(0.0),
                    })
                }
                News::Progress(Progress::Done { .. }) => running.done = true,
            }
        }
        if let Some(status) = status {
            self.set_status(id, status);
        }
        let exit = exit?;
        let running = self.running.take()?;
        Some(self.ended(running, exit))
    }

    fn ended(&mut self, running: Running, exit: ExitStatus) -> Outcome {
        let id = running.id;
        let title = self.title(id);
        if running.done && exit.success() {
            self.set_status(id, Status::Done);
            let out = self.job(id).map(|j| j.out.clone()).unwrap_or_default();
            return Outcome::Done { title, out };
        }
        let error = running
            .error
            .unwrap_or_else(|| format!("the render stopped ({exit})"));
        self.remove_part(id);
        self.set_status(id, Status::Failed(error.clone()));
        Outcome::Failed { title, error }
    }
}

#[cfg(test)]
mod tests;
