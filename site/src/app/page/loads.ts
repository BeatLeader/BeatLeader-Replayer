// A load from its request to its playback, the staged switches and the playback controls.
import { loaderHooks } from "./load-hooks.ts";
import { Loader } from "../load/loader.ts";
import { sameMapView } from "../load/query.ts";
import { commitWait, stagedPlayer } from "../load/stage.ts";
import { timeline_buffered } from "../pkg/bsr_web.js";
import { canvas } from "./canvas.ts";
import { embedCamera } from "./embed.ts";
import { crashed, fail, hideError, playerDead } from "./errors.ts";
import { videoCover } from "./environment.ts";
import { mapViewLoad, stopLocalWatch } from "./map-view.ts";
import { noFrames } from "./no-frames.ts";
import { syncPassThrough, updateHiddenPill } from "./preview.ts";
import { leaveLive } from "./live-view.ts";
import {
  bsr,
  currentTime,
  duration,
  gameSettings,
  held,
  mark,
  page,
  params,
  recordedSaber,
  settings,
  timeParam,
  type Load,
  type MapView,
} from "./state.ts";

export function status() {
  const load = page.load;
  if (!load) return;
  const lines: string[] = [];
  const timing = bsr.timing;
  if (load.message) lines.push(load.message);
  if (load.session) {
    const s = JSON.parse(page.player.replay_status());
    if (!s.framesComplete && !load.live)
      lines.push(
        `frames ${s.framesReceived}${s.frameCount ? " / " + s.frameCount : ""}`,
      );
    const song = page.song;
    if (song.copyLimited && song.loadedSeconds < song.duration - 1)
      lines.push(`song ${song.loadedSeconds.toFixed(0)} s decoded`);
    if (load.env && !load.envDone) lines.push(`environment ${load.env}…`);
    load.loadedFrames = s.framesComplete ? Infinity : s.lastFrameTime || 0;
  } else {
    if (load.preview) {
    } else if (timing.replayHead === undefined) lines.push("replay…");
    else if (!load.loader.replayReady) lines.push("replay frames…");
    if (!load.loader.mapReady) lines.push("map…");
    if (load.env && !load.envDone) lines.push(`environment ${load.env}…`);
  }
  page.view.loading = lines.join("\n");
}

export function startPlayback(load: Load) {
  const { song, hitSounds } = page;
  if (
    load !== page.load ||
    load.started ||
    !load.ready ||
    page.embeddedTransport.playing === false
  )
    return;
  if (load.live && load.live.startAt && held === null)
    load.startTime = load.live.startAt();
  if (load.keepSong && !load.songStarts) {
    load.started = true;
    if (load.live && held === null) song.seek(load.startTime);
    if (load.resumeSong && held === null) song.resume();
    hitSounds.resync();
    mark("playback");
    load.message = "";
    return;
  }
  if (held === null && (!load.gesture || song.context.state !== "running")) {
    if (load.gesture && song.context.state !== "running")
      song
        .resumeContext()
        .then(() => song.context.state === "running" && startPlayback(load));
    if (!load.gesture || song.context.state !== "running") {
      load.waitingGesture = true;
      return;
    }
  }
  load.waitingGesture = false;
  load.started = true;
  if (held === null) song.start(load.startTime);
  hitSounds.resync();
  mark("playback");
  load.message = "";
}

// After the start a click changes nothing: a stray click or a camera drag's end must not restart a finished replay.
export function userGesture() {
  const song = page.song;
  page.embeddedTransport.playing = true;
  page.hadGesture = true;
  const load = page.load;
  if (!load) {
    if (page.liveView && !page.unlocked) {
      page.unlocked = true;
      song.unlock();
    }
    return;
  }
  load.gesture = true;
  if (!page.unlocked && !load.started) {
    page.unlocked = true;
    song.unlock();
  }
  // a started replay's suspended context holds the song time: a resume here ran the scene on without the music
  if (load.started) return;
  if (song.context.state !== "running")
    song.resumeContext().then(() => startPlayback(load));
  startPlayback(load);
}

export interface LoadOptions {
  startTime?: number;
  preview?: boolean;
  keepSong?: boolean;
  mapView?: MapView | null;
  swap?: boolean;
  stage?: boolean;
  liveStage?: boolean;
  keepCanvas?: boolean;
  live?: ((l: Load) => Load["live"]) | null;
}

export function newLoad(
  open: (loader: Loader) => unknown,
  {
    startTime = 0,
    preview = false,
    keepSong = false,
    mapView = null,
    swap = false,
    stage = true,
    liveStage = false,
    keepCanvas = false,
    live = null,
  }: LoadOptions = {},
): Load {
  const { player, song, playlist } = page;
  canvas.style.visibility = "";
  if (!live) leaveLive();
  if (page.pending) dropPending();
  const previous = page.load;
  const previousView = previous && previous.mapView;
  if (swap) keepSong = true;
  const staged = ((swap && stage) || liveStage) && stagesFrom(previous);
  const resumeSong =
    !staged &&
    swap &&
    held === null &&
    (song.playing || !!(previous && previous.resumeSong && !previous.started));
  if (!staged) {
    if (page.load) page.load.loader.abort();
    stopLocalWatch();
    page.startPage.hide();
    if (!gameSettings && !page.overlay.enabled && !keepSong && !keepCanvas)
      page.loadBg.show(true);
    if (!keepSong) song.release();
    if (swap && song.playing) song.pause();
  }
  page.timeBase = performance.now();
  bsr.timeBase = Math.round(page.timeBase);
  bsr.pageTiming = bsr.pageTiming || bsr.timing;
  bsr.timing = {};
  bsr.events = [];
  const first = page.loads++ === 0;
  const whole =
    params.get("whole") === "1" || !!settings.get("downloadFilesFirst");
  const gesture =
    held !== null ||
    (first && timeParam !== null) ||
    page.hadGesture ||
    settings.shouldAutoplayOnLoad();
  const load: Load = {
    loader: undefined as unknown as Loader,
    session: null,
    env: null,
    envDone: false,
    songReady: keepSong,
    songSource: keepSong ? { kept: true } : null,
    vivifyDone: false,
    ready: false,
    started: false,
    finished: false,
    gesture: gesture || keepSong,
    startTime,
    loadedFrames: 0,
    message: "",
    drawn: false,
    shown: false,
    preview,
    keepSong,
    mapView: mapView ? { ...mapView } : null,
    swap,
    resumeSong,
    first,
    stage: staged ? "pending" : null,
    deferred: staged ? [] : null,
    stageFresh: !!staged && liveStage && !swap,
    keepCanvas: keepCanvas && !staged,
    scoreId:
      !preview && page.currentSource && page.currentSource.scoreId
        ? String(page.currentSource.scoreId)
        : null,
    previousView,
    maybeStart: () => maybeStart(),
    sessionIn: () => {},
  };
  if (swap && previous) {
    load.cinemaScene = previous.cinemaScene;
    load.heldPcm = previous.heldPcm;
    load.heldSeconds = previous.heldSeconds;
  }
  const later = (fn: () => void) =>
    load.deferred ? load.deferred.push(fn) : fn();
  const gone = () => load !== page.load && load !== page.pending;
  if (!staged) resetPage(load);
  const maybeStart = () => {
    if (
      load === page.load &&
      load.session &&
      load.envDone &&
      !load.coverChecked
    ) {
      load.coverChecked = true;
      videoCover(load);
    }
    // also waits for the session's first frame on screen: the GPU process compiles new pipelines first (up to a second in Chrome)
    const shown = load.shown || (noFrames() && page.objectsLoaded);
    if (
      load !== page.load ||
      load.ready ||
      !load.session ||
      !load.envDone ||
      !load.songReady ||
      !load.vivifyDone ||
      !shown
    )
      return;
    if (held !== null && load.heldPcm) {
      const a = JSON.parse(player.audio_link_state());
      if (a.wanted && a.reads && !(a.analysis && a.analysis.exact)) return;
    }
    // a start past the song's beginning only its copy plays: its decoded prefix reaches it first
    if (
      held === null &&
      song.copyLimited &&
      song.loadedSeconds < load.startTime + 1
    )
      return;
    load.ready = true;
    load.message = "";
    mark("ready");
    startPlayback(load);
  };
  const songPlayable = () => {
    if (load !== page.load) return;
    mark("songPlayable");
    load.songReady = true;
    if (
      load.live &&
      load.started &&
      held === null &&
      song.playing &&
      !song.source
    )
      song.start(song.currentTime());
    maybeStart();
  };
  const songFailed = (e: unknown) => {
    console.warn("The song does not play", e);
    if (load !== page.load) return;
    song.noSong();
    songPlayable();
  };
  const heldSong = (
    bytes: Uint8Array | null | undefined | Promise<Uint8Array | null>,
  ) => {
    if (load !== page.load || load.heldSong) return;
    load.heldSong = true;
    Promise.resolve(bytes)
      .then((b) => (b && b.length ? song.decodeHeld(b) : 0))
      .catch((e) => (console.warn("The song does not load", e), 0))
      .then((seconds: number) => {
        if (load !== page.load) return;
        load.heldSeconds = seconds;
        load.heldPcm = seconds > 0;
        if (seconds > 0) player.set_song_length(seconds);
        songPlayable();
      });
  };
  const wholeSong = () => {
    const bytes = player.take_song();
    if (held !== null)
      return (bytes || !load.loader.folderUrl) && heldSong(bytes);
    const keep = load.live && load.started ? keepClock : <T>(f: () => T) => f();
    if (bytes) {
      keep(() => song.loadBytes(bytes, { whole: true })).then(
        songPlayable,
        songFailed,
      );
    } else {
      keep(() => song.noSong());
      songPlayable();
    }
  };
  later(() => {
    song.onTrace = (step: string, at: number) =>
      step === "decoded" && mark("songDecoded", at);
    song.onAudioStart = () => {
      if (load !== page.load || load.audioStarted) return;
      load.audioStarted = true;
      mark("songAudio");
      playlist.prefetchNext();
    };
  });
  const hooks = loaderHooks({
    l: load,
    staged: !!staged,
    startTime,
    whole,
    later,
    gone,
    maybeStart,
    songPlayable,
    songFailed,
    heldSong,
    wholeSong,
  });
  load.sessionIn = hooks.ready;
  load.loader = new Loader(
    staged ? stagedPlayer(player, load) : player,
    hooks,
    {
      startTime: held !== null ? held : startTime,
      whole,
      mirror: params.get("mirror") !== "0",
      customLevels: page.customLevels,
      song: held === null,
      keepSong,
      keepMap: swap && previous ? previous.loader : null,
      holdMap: !!mapView,
    },
  );
  if (live) load.live = live(load);
  if (staged) {
    page.pending = load;
    bsr.pending = load;
    if (!liveStage) switching(load);
  } else {
    page.load = load;
    bsr.load = load;
    updateHiddenPill();
  }
  Promise.resolve(open(load.loader)).catch((e) => hooks.failed(String(e)));
  return load;
}

export type PushedSongOf = NonNullable<Load["pushed"]>;

function stagesFrom(l: Load | null): boolean {
  return !!(l && l.session && params.get("swap") !== "0" && !playerDead());
}

export function keepClock<T>(fn: () => T): T {
  const song = page.song;
  const time = song.currentTime();
  const playing = song.playing;
  const r = fn();
  if (playing && held === null) song.start(time);
  return r;
}

function installStaged(load: Load) {
  resetPage(load);
  page.load = load;
  bsr.load = load;
  updateHiddenPill();
  const deferred = load.deferred || [];
  load.deferred = null;
  for (const f of deferred) f();
}

function commitSwap(load: Load): boolean {
  const { player, song, hitSounds } = page;
  const previous = page.load;
  const time = currentTime();
  const at = performance.now();
  const json = player.stage_commit();
  if (!json) return false;
  page.pending = null;
  bsr.pending = null;
  load.stage = "committed";
  if (previous) previous.loader.abort();
  load.startTime = load.live && load.live.startAt ? load.live.startAt() : time;
  installStaged(load);
  syncPassThrough(load);
  if (previous && previous.started && held === null) load.started = true;
  else if (!(previous && previous.started)) load.songStarts = true;
  if (load.live && load.started) {
    const later = load.songLater;
    load.songLater = null;
    if (!load.keepSong) song.noSong();
    song.start(load.startTime);
    if (later) later();
  }
  load.commitMs = +(performance.now() - at).toFixed(1);
  mark("committed");
  load.sessionIn(JSON.parse(json));
  if (load.started) {
    mark("playback");
    hitSounds.resync();
  }
  switching(null);
  return true;
}

export function promote(load: Load) {
  if (page.pending !== load) return;
  const previous = page.load;
  page.pending = null;
  bsr.pending = null;
  load.stage = "promoted";
  page.player.stage_cancel();
  if (previous) previous.loader.abort();
  stopLocalWatch();
  installStaged(load);
  switching(null);
}

export function dropPending() {
  const load = page.pending;
  if (!load) return;
  page.pending = null;
  bsr.pending = null;
  load.stage = "cancelled";
  load.loader.abort();
  page.player.stage_cancel();
  switching(null);
}

export function tryCommit() {
  const load = page.pending;
  if (!load || load.stage !== "pending") return;
  const time = currentTime();
  let status = null;
  if (load.stagedSession) {
    try {
      status = JSON.parse(load.loader.player.replay_status() || "null");
    } catch {}
  }
  const wait = commitWait(load, status, time, page.objectsLoaded);
  bsr.stageWait = wait;
  if (wait !== null) return;
  try {
    commitSwap(load);
  } catch (error) {
    if (crashed()) return;
    if (page.pending === load) promote(load);
    fail(String(error));
  }
}

function switching(load: Load | null) {
  document.documentElement.classList.toggle("switching", !!load);
  if (page.mapLeaderboard)
    page.mapLeaderboard.setPending(
      load ? (load.preview ? "preview" : load.scoreId || null) : null,
    );
}

function resetPage(load: Load) {
  bsr.error = undefined;
  hideError();
  page.ui.reset();
  page.info.reset();
  page.colors.recordedColors();
  page.hitScoresUi.recordedProfile();
  page.switches.recordedEffects();
  page.switches.recordedEnvironment();
  recordedSaber(null);
  page.introSkip.reset();
  page.random.reset();
  page.gameView.reset(load.first);
  page.hitSounds.reset();
  if (!load.swap) page.cinema.reset();
  page.switches.reset();
  if (!load.swap) page.mapSettings.newLoad();
  page.previewUi.load(load.preview, !!load.mapView);
  page.gameView.setPreview(load.preview);
  page.cameras.setPreview(load.preview);
  embedCamera();
  mapViewLoad(
    load,
    load.keepSong,
    sameMapView(load.previousView, load.mapView),
  );
}

export function buffered(
  load: Load,
  d: number,
): { fraction: number; title: string } | null {
  const song = page.song;
  const frames = load.loadedFrames;
  const songAt = song.copyLimited ? song.loadedSeconds : Infinity;
  const part = timeline_buffered(frames, songAt, d);
  if (!part) return null;
  const { fraction, title } = part;
  part.free();
  return { fraction, title };
}

export function seek(time: number) {
  const load = page.load;
  if (!load || !load.session) return;
  const liveView = page.liveView;
  if (load.live && liveView) time = liveView.clampSeek(time);
  time = Math.max(
    0,
    Math.min(load.live && !(duration() > 0) ? time : duration(), time),
  );
  if (load.live && liveView) liveView.seeked(time);
  load.finished = false;
  if (!load.started) load.startTime = time;
  else page.song.seek(time);
  page.hitSounds.resync();
  page.cameras.snap();
}

export function holdForScrub(pressed: boolean) {
  const load = page.load;
  if (!load) return;
  if (pressed) {
    if (load.scrubPaused || !load.started || held !== null) return;
    if (!page.song.playing) return;
    page.song.pause();
    load.scrubPaused = true;
    return;
  }
  if (!load.scrubPaused) return;
  load.scrubPaused = false;
  const liveHolding = !!(load.live && page.liveView && page.liveView.holding);
  if (!load.finished && !page.song.playing && !liveHolding) page.song.resume();
}

export function scrubHeld(): boolean {
  return !!(page.load && page.load.scrubPaused);
}

export function togglePlay() {
  const load = page.load;
  if (!load || held !== null) return;
  if (!load.started) return userGesture();
  if (load.scrubPaused) {
    load.scrubPaused = false;
    return;
  }
  if (load.live && page.liveView && page.liveView.togglePlay()) return;
  if (load.finished) return restart();
  if (page.song.playing) page.song.pause();
  else page.song.resume();
}

export function restart() {
  const load = page.load;
  if (!load || !load.started) return;
  load.finished = false;
  page.song.seek(0);
  if (!page.song.playing) page.song.resume();
  page.hitSounds.resync();
  page.cameras.snap();
}
