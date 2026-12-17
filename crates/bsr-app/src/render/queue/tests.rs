use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;

/// The argument that makes the ignored tests below act as a render process.
const FAKE: &str = "bsr-fake-render";

/// Beside the test binary, unique per run.
fn folder(tag: &str) -> PathBuf {
    let folder = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join(format!(
            "bsr-render-queue-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn spec(folder: &Path, title: &str, clip: Option<ClipSpec>) -> JobSpec {
    JobSpec {
        title: title.to_owned(),
        source: vec!["https://replay.beatleader.com/?scoreId=1".to_owned()],
        folder: folder.to_owned(),
        size: (1920, 1080),
        fps: 60,
        bitrate: 14_929_920,
        codec: VideoCodec::Hevc,
        clip,
        inherited: vec!["--settings=s.json".to_owned()],
    }
}

#[test]
fn jobs_carry_the_render_arguments() {
    let folder = folder("arguments");
    let mut queue = RenderQueue::default();
    let (first, video) = queue.add(spec(&folder, "Player - Song (Expert+)", None));
    assert_eq!(video, folder.join("Player - Song (Expert+).mp4"));
    assert_eq!(
        queue.jobs[0].arguments,
        [
            format!("--render={}", video.display()),
            "--size=1920x1080".to_owned(),
            "--render-fps=60".to_owned(),
            "--render-bitrate=14929".to_owned(),
            "--render-codec=hevc".to_owned(),
            "--new-instance".to_owned(),
            "--settings=s.json".to_owned(),
            "https://replay.beatleader.com/?scoreId=1".to_owned(),
        ]
    );
    let (second, again) = queue.add(spec(&folder, "Player - Song (Expert+)", None));
    assert_eq!(again, folder.join("Player - Song (Expert+) (2).mp4"));
    assert_ne!(first, second);
    let clip = ClipSpec {
        from: 61.5,
        until: 64.25,
        crop: [0.25, 0.0, 0.75, 1.0],
        size: (480, 540),
        format: crate::render::ClipFormat::Webp,
    };
    let (_, webp) = queue.add(spec(&folder, "Song 1m01s", Some(clip)));
    assert_eq!(webp, folder.join("Song 1m01s.webp"));
    let gif = ClipSpec {
        format: crate::render::ClipFormat::Gif,
        ..clip
    };
    let (_, gif) = queue.add(spec(&folder, "Song 1m01s", Some(gif)));
    assert_eq!(gif, folder.join("Song 1m01s.gif"));
    assert_eq!(
        queue.jobs[2].arguments[3..6],
        [
            "--clip=61.5,64.25".to_owned(),
            "--crop=0.25,0,0.75,1".to_owned(),
            "--clip-size=480x540".to_owned(),
        ]
    );
    assert!(queue.jobs.iter().all(|j| j.status == Status::Waiting));
}

#[test]
fn finished_jobs_wait_again_or_leave() {
    let folder = folder("finished");
    let mut queue = RenderQueue::default();
    let ids: Vec<u64> = (0..3)
        .map(|_| queue.add(spec(&folder, "Song", None)).0)
        .collect();
    queue.set_status(ids[0], Status::Done);
    queue.set_status(ids[1], Status::Failed("no".into()));
    queue.retry(ids[0]);
    queue.retry(ids[1]);
    assert_eq!(queue.jobs[0].status, Status::Done);
    assert_eq!(queue.jobs[1].status, Status::Waiting);
    queue.clear_finished();
    assert_eq!(queue.jobs.len(), 2);
    queue.remove(ids[2]);
    assert_eq!(
        queue.jobs.iter().map(|j| j.id).collect::<Vec<_>>(),
        [ids[1]]
    );
    queue.active = true;
    queue.pause();
    assert!(!queue.active);
    assert_eq!(queue.running_id(), None);
}

#[test]
fn a_job_that_cannot_start_fails_and_the_queue_goes_on() {
    let exe = std::env::current_exe().unwrap();
    let mut queue = RenderQueue::default();
    let (id, _) = queue.add(spec(&exe.join("not a folder"), "Song", None));
    queue.active = true;
    let outcomes = queue.tick();
    assert!(matches!(
        &outcomes[..],
        [Outcome::Failed { title, .. }] if title == "Song"
    ));
    assert!(matches!(queue.job(id).unwrap().status, Status::Failed(_)));
    assert!(!queue.active);
    assert!(queue.tick().is_empty());
}

/// A job whose render process is this test binary running the ignored test `test`.
fn fake_job(queue: &mut RenderQueue, test: &str, out: PathBuf) -> u64 {
    queue.last_id += 1;
    queue.jobs.push(Job {
        id: queue.last_id,
        title: test.to_owned(),
        arguments: [
            "--exact",
            "--ignored",
            "--nocapture",
            &format!("render::queue::tests::{test}"),
            FAKE,
        ]
        .map(str::to_owned)
        .to_vec(),
        out,
        status: Status::Waiting,
    });
    queue.active = true;
    queue.last_id
}

fn outcome(queue: &mut RenderQueue) -> Outcome {
    let since = Instant::now();
    loop {
        if let Some(outcome) = queue.tick().pop() {
            return outcome;
        }
        assert!(
            since.elapsed() < Duration::from_secs(60),
            "the render did not end"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_render_ends_done_after_its_last_line() {
    let folder = folder("done");
    let mut queue = RenderQueue::default();
    for run in 0..3 {
        let out = folder.join(format!("{run}.gif"));
        let id = fake_job(&mut queue, "fake_render", out.clone());
        assert_eq!(
            outcome(&mut queue),
            Outcome::Done {
                title: "fake_render".into(),
                out
            }
        );
        assert_eq!(queue.job(id).unwrap().status, Status::Done);
    }
}

#[test]
fn a_failed_render_tells_why_and_leaves_no_part() {
    let folder = folder("failed");
    let out = folder.join("x.mp4");
    std::fs::write(part_path(&out), b"").unwrap();
    let mut queue = RenderQueue::default();
    let id = fake_job(&mut queue, "fake_failure", out.clone());
    let error = "the replay did not load".to_owned();
    assert_eq!(
        outcome(&mut queue),
        Outcome::Failed {
            title: "fake_failure".into(),
            error: error.clone()
        }
    );
    assert_eq!(queue.job(id).unwrap().status, Status::Failed(error));
    assert!(!part_path(&out).exists());
}

fn acting() -> bool {
    std::env::args().any(|a| a == FAKE)
}

#[test]
#[ignore = "a render process of the tests above"]
fn fake_render() {
    if !acting() {
        return;
    }
    let mut out = std::io::stdout();
    for progress in [
        Progress::Loading,
        Progress::Rendering {
            done: 0.0,
            total: 1.0,
            speed: None,
            hardware: None,
            size: Some([16, 16]),
            fps: Some(25),
        },
        Progress::Done {
            path: "x.gif".into(),
        },
    ] {
        writeln!(out, "{}", progress.line()).unwrap();
    }
    out.flush().unwrap();
}

#[test]
#[ignore = "a render process of the tests above"]
fn fake_failure() {
    if !acting() {
        return;
    }
    writeln!(std::io::stdout(), "{}", Progress::Loading.line()).unwrap();
    writeln!(std::io::stderr(), "bsr-app: the replay did not load").unwrap();
    std::process::exit(1);
}
