// The frame loop; timers for a hidden tab (no animation frames there).
import { IS_FIREFOX, IS_SAFARI } from "../audio/browser.ts";
import { FramePacer } from "../frame-pacer.ts";
import { GpuQueue, queueLimit } from "../gpu-queue.ts";
import { fitCanvas, gpuBoundCheck, halveCanvasBudget } from "./canvas.ts";
import { fail, gpuStatus, playerDead } from "./errors.ts";
import { loadingText as waitingText } from "./loading-text.ts";
import { buffered, scrubHeld, status, tryCommit } from "./loads.ts";
import { noFrames, renderFrame } from "./no-frames.ts";
import {
  benchFps,
  bsr,
  currentTime,
  diag,
  duration,
  held,
  mark,
  page,
  params,
  settings,
  type Frame,
} from "./state.ts";

// the render's frame (src/app/render/in-frame.ts) until its render draws the frames itself
const FRAME_TIMER_MS = 50;

export function startLoop() {
  setInterval(() => {
    if (!noFrames()) return;
    if (page.pending) tryCommit();
    if (page.load && !page.load.ready) page.load.maybeStart();
  }, 100);

  if (diag) {
    let beat = performance.now();
    setInterval(() => {
      const n = performance.now();
      if (n - beat > 50 && bsr.events.length < 50)
        bsr.events.push({
          at: Math.round(beat - page.timeBase),
          main: Math.round(n - beat),
        });
      beat = n;
    }, 10);
  }

  const {
    player,
    song,
    ui,
    huds,
    cameras,
    cinema,
    hitScores,
    introSkip,
    mapTools,
    overlay,
    media,
    hitSounds,
  } = page;
  const t0 = performance.now();
  let last = t0;
  let count = 0;
  const frameTimes: number[] = [];
  let fpsText = { fps: 0, replayFps: 0, at: 0 };
  let songLength = 0;
  let mediaAt = 0;
  let benchFrame = 0;
  let nextDraw = 0;
  let drawInterval = 0;
  const bench: object[] = [];
  if (benchFps !== null) bsr.bench = bench;
  const gpuQueue = new GpuQueue(
    queueLimit({ safari: IS_SAFARI, firefox: IS_FIREFOX }),
  );
  let heldBefore = 0;
  const pacer = new FramePacer(gpuQueue, () =>
    benchFps !== null || playerDead()
      ? null
      : {
          pending: player.gpu_frames_pending(),
          oldest: player.gpu_frames_oldest(),
        },
  );
  const schedule = (loop: FrameRequestCallback) => {
    if (renderFrame) setTimeout(() => loop(performance.now()), FRAME_TIMER_MS);
    else pacer.next(loop, drawInterval ? nextDraw : 0);
  };
  const loop = (now: number) => {
    if (playerDead()) return;
    const cap = settings.num("fpsLimit");
    const interval =
      cap > 0 && benchFps === null ? 1000 / Math.min(240, cap) : 0;
    if (interval !== drawInterval) {
      nextDraw = now;
      drawInterval = interval;
    }
    if (!pacer.draws(now, interval ? nextDraw : 0)) {
      schedule(loop);
      return;
    }
    nextDraw = interval
      ? nextDraw +
        Math.max(1, Math.floor((now - nextDraw) / interval) + 1) * interval
      : now;
    if (
      page.rendering ||
      overlay.mode === "closed" ||
      (!page.load && page.startPage.visible)
    ) {
      last = now;
      schedule(loop);
      return;
    }
    const loopStart = performance.now();
    const [w, h] = fitCanvas(now);
    player.resize(w, h);
    gpuStatus(halveCanvasBudget);
    if (page.pending) tryCommit();
    const load = page.load;
    const liveView = page.liveView;
    const started = load && load.started;
    let time = load ? currentTime() : (now - t0) / 1000;
    const benching = benchFps !== null && started && !bsr.benchDone;
    if (benching) {
      const end =
        parseFloat(params.get("benchEnd")!) ||
        (load!.session && load!.session.replayEnd) ||
        duration();
      time = held! + benchFrame / benchFps!;
      if (time > end) {
        bsr.benchDone = true;
        time = end;
      }
      benchFrame++;
      player.set_profile(true);
    }
    if (liveView && load && load.live) {
      liveView.frame(time, now);
      time = currentTime();
    }
    const songPlaying = !!(
      load &&
      load.started &&
      song.playing &&
      held === null
    );
    const isPlaying = songPlaying || scrubHeld();
    cameras.update(Math.min(1, (now - last) / 1000));
    try {
      cinema.beforeFrame();
    } catch (e) {
      console.warn("Cinema", e);
    }
    const a = performance.now();
    try {
      const scene =
        load &&
        load.session &&
        !load.preview &&
        !settings.get("interpolateFrames")
          ? player.frame_time(time)
          : time;
      if (!(load && (load.swap || load.keepCanvas) && !load.session)) {
        hitScores.frame(
          scene,
          !!(load && load.session) &&
            !load.preview &&
            settings.get("lightshowMode") !== "full-lightshow",
        );
        player.frame(scene);
      }
    } catch (error) {
      fail(String(error));
      return;
    }
    const b = performance.now();
    try {
      cinema.frame(time, songPlaying, song.speed);
    } catch (e) {
      console.warn("Cinema", e);
    }
    if (benching && !bsr.benchDone) {
      const s = JSON.parse(player.frame_profile());
      bench.push({
        t: time,
        cpu: b - a,
        split: [s.game, s.lights, s.tracks, s.applyLights, s.objects, s.render],
      });
    }
    // the rAF after the first session frame: that frame has been presented
    if (load && load.drawn && !load.shown) {
      load.shown = true;
      page.loadBg.show(false);
      mark("firstFrame");
      load.maybeStart();
    }
    if (
      load &&
      load.session &&
      load.envDone &&
      page.objectsLoaded &&
      !load.drawn
    )
      load.drawn = true;
    if (load && load.shown && !load.ready) load.maybeStart();
    if (
      load &&
      load.session &&
      (load.firstFrames || (load.firstFrames = [])).length < 30
    )
      load.firstFrames.push({
        at: Math.round(a - page.timeBase),
        cpu: +(b - a).toFixed(2),
        dt: +(now - last).toFixed(1),
        t: +time.toFixed(3),
      });
    const frames = bsr.frames;
    const entry: Frame = {
      dt: now - last,
      cpu: b - a,
      t: time,
      ui: 0,
      held: gpuQueue.held - heldBefore,
    };
    heldBefore = gpuQueue.held;
    frames.push(entry);
    if (now - last > 50 && bsr.events.length < 50)
      bsr.events.push({
        at: Math.round(a - page.timeBase),
        dt: Math.round(now - last),
        cpu: +(b - a).toFixed(1),
      });
    if (frames.length > 600) frames.shift();
    if (load && load.session && benchFps === null) gpuBoundCheck(now, frames);
    last = now;
    count++;
    frameTimes.push(now);
    while (frameTimes.length && frameTimes[0] <= now - 1000) frameTimes.shift();
    const total = duration();
    if (load && load.session) {
      // no intro skip while live: nothing past the newest frame is recorded
      if (!load.live) introSkip.tick(time, song.duration);
      if (
        song.duration > 0 &&
        (song.duration !== songLength ||
          (load.keepSong && !load.songLengthSent))
      ) {
        songLength = song.duration;
        load.songLengthSent = true;
        player.set_song_length(songLength);
      }
    }
    if (now - fpsText.at >= 100)
      fpsText = {
        fps: frameTimes.length,
        replayFps: load && load.session ? player.replay_fps(time) : 0,
        at: now,
      };
    const session = !!(load && load.session);
    let loadingText = "";
    if (load && !bsr.error && !load.swap) loadingText = waitingText(load);
    const liveHold = liveView && load && load.live ? liveView.holdText() : null;
    if (liveView && load && load.live && !session && !bsr.error && !load.swap)
      loadingText = load.keepCanvas ? "" : liveView.loadingText(load);
    if (liveHold && session) loadingText = liveHold;
    huds.update({
      session,
      preview: !!(
        load &&
        (load.preview || (load.live && load.live.kind === "menu"))
      ),
      // nothing is paused before the replay can start: the loading text says what it waits for
      paused:
        session &&
        held === null &&
        load!.ready &&
        !isPlaying &&
        !(load && load.finished) &&
        !(load && load.waitingGesture) &&
        !liveHold &&
        !page.inspect.still &&
        !page.editing,
      finished: !!(load && load.finished && !load.live),
      gesture: !!(
        load &&
        load.ready &&
        !load.started &&
        load.waitingGesture &&
        !page.inspect.still &&
        !page.editing
      ),
      loadingText,
      fps: fpsText.fps,
      replayFps: fpsText.replayFps,
    });
    ui.update(time, {
      duration: total,
      playing: isPlaying,
      waiting: !!loadingText && session && !load!.live,
      buffered: session ? buffered(load!, total) : null,
    });
    page.clip.update();
    page.inspect.update(now);
    if (mapTools.bookmarks.on && total !== mapTools.bookmarks.laidOutFor)
      mapTools.bookmarks.layout();
    if (load && load.session) page.gameView.update(time, now);
    if (now - mediaAt >= 100) {
      mediaAt = now;
      media.update(time, total, isPlaying);
    }
    if (count % 15 === 0) {
      status();
      overlay.reportScore();
      if (
        load &&
        load.session &&
        !load.framesDoneForHits &&
        now - (load.hitsAt || 0) > 2000
      ) {
        load.hitsAt = now;
        const s = JSON.parse(player.replay_status());
        hitSounds.refreshTimes(false, String(s.framesReceived));
        if (s.framesComplete) load.framesDoneForHits = true;
      }
    }
    entry.ui = performance.now() - loopStart - (b - a);
    if (diag && count % 30 === 0) {
      const n = Math.min(120, frames.length);
      const cpu = frames.slice(-n).reduce((sum, x) => sum + x.cpu, 0) / n;
      const li = load && load.info;
      const title = li
        ? `${li.song || ""}${li.player ? " · " + li.player : ""}`
        : "";
      page.view.diagnostics = `${bsr.env || ""}${title ? " · " + title : ""} · frame cpu ${cpu.toFixed(3)} ms`;
    }
    schedule(loop);
  };
  schedule(loop);
}
