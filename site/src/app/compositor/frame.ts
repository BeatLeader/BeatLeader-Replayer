// The compositor's frame: each visible view's player prepared and drawn, the state and scores reported.
import { IS_FIREFOX, IS_SAFARI } from "../audio/browser.ts";
import { FramePacer } from "../frame-pacer.ts";
import { GpuQueue, queueLimit } from "../gpu-queue.ts";
import { Hud } from "../hud/hud.ts";
import type { Compositor as GpuCompositor } from "../pkg/bsr_web.js";
import { visibleViews, updateLabels, updateLabelStates } from "./layout.ts";
import { report } from "./errors.ts";
import type { Entry } from "./entry.ts";
import { syncAudio, liveClock, clock, startSong } from "./audio.ts";
import { compositor } from "./state.ts";
import { duration, mapHash, state, scoreOf } from "./status.ts";

const pacer = new FramePacer(
  new GpuQueue(queueLimit({ safari: IS_SAFARI, firefox: IS_FIREFOX })),
  () =>
    compositor.disposed || !compositor.gpu
      ? null
      : {
          pending: compositor.gpu.gpu_frames_pending(),
          oldest: compositor.gpu.gpu_frames_oldest(),
        },
);

// an uncaptured error (out of memory at a large canvas) halves the canvas pixel budget; a lost device is fatal
function gpuStatus(gpu: GpuCompositor) {
  const status = gpu.gpu_status();
  if (!status) return;
  if (!status.startsWith("error"))
    throw new Error(`device lost: ${status.slice(6)}`);
  console.warn(`[gpu] ${status}`);
  const pixels = compositor.canvas.width * compositor.canvas.height;
  if (pixels > 1920 * 1080)
    compositor.canvasBudget = Math.max(1920 * 1080, Math.floor(pixels / 2));
}

export function frame(now: number) {
  if (compositor.disposed || !compositor.gpu) return;
  let due = 0;
  try {
    const cpuStart = performance.now();
    const views = compositor.config.enabled ? visibleViews() : [];
    const visiblePlayers = new Set(views.map((v) => v.player));
    const caps = [...visiblePlayers]
      .map((id) => compositor.players.get(id)?.settings.num("fpsLimit"))
      .filter((n): n is number => n !== undefined && n > 0);
    const fps = caps.length ? Math.min(...caps) : 0;
    const interval = fps ? 1000 / fps : 0;
    if (interval) due = compositor.lastFrame + interval;
    if (!pacer.draws(now, due)) return;
    // without vsync it waited until `due`: counted from there, the limit is met
    compositor.lastFrame = pacer.unsynced ? Math.max(due, now - interval) : now;
    if (interval) due = compositor.lastFrame + interval;
    gpuStatus(compositor.gpu);
    const ratio = Math.min(
      devicePixelRatio || 1,
      2,
      compositor.maxCanvas / compositor.cssWidth,
      compositor.maxCanvas / compositor.cssHeight,
      Math.sqrt(
        compositor.canvasBudget / (compositor.cssWidth * compositor.cssHeight),
      ),
    );
    const width = Math.max(1, Math.round(compositor.cssWidth * ratio)),
      height = Math.max(1, Math.round(compositor.cssHeight * ratio));
    if (
      compositor.canvas.width !== width ||
      compositor.canvas.height !== height
    ) {
      compositor.canvas.width = width;
      compositor.canvas.height = height;
      compositor.gpu.resize(width, height);
      updateLabels();
    }
    syncAudio();
    liveClock();
    const time = clock();
    if (
      compositor.preroll &&
      compositor.owner &&
      time + compositor.owner.offset >= 0
    )
      startSong(time + compositor.owner.offset);
    if (
      compositor.owner?.ready &&
      compositor.owner.live &&
      !visiblePlayers.has(compositor.owner.id) &&
      compositor.owner.player.live_apply(time + compositor.owner.offset, 0.1)
    )
      compositor.hitSounds.refreshTimes(true);
    if (
      !compositor.owner?.live &&
      compositor.started &&
      time >= duration() &&
      duration() > 0
    ) {
      if (compositor.config.settings.loopReplays) {
        compositor.song.seek(compositor.owner?.offset || 0);
        compositor.hitSounds.resync();
      } else {
        compositor.wantedPlaying = false;
        compositor.song.pause();
      }
    }
    for (const entry of compositor.players.values()) entry.drawn = false;
    if (compositor.gpu.begin()) {
      const prepared = new Set<Entry>();
      for (const view of views) {
        const entry = compositor.players.get(view.player);
        if (!entry?.ready || entry.error) continue;
        if (
          entry.live &&
          compositor.owner?.live &&
          mapHash(entry) !== mapHash(compositor.owner)
        ) {
          entry.drawn = false;
          continue;
        }
        let local = Math.max(0, time + entry.offset);
        if (entry.live) {
          if (entry.live.first !== null && local < entry.live.first - 0.05)
            continue;
          local = Math.min(local, entry.live.edge ?? local);
        }
        const [nx, ny, nw, nh] = view.rect;
        const x = Math.round(nx * width),
          y = Math.round(ny * height);
        const w = Math.max(1, Math.round((nx + nw) * width) - x),
          h = Math.max(1, Math.round((ny + nh) * height) - y);
        if (!prepared.has(entry)) {
          if (
            entry.live &&
            entry.player.live_apply(local, 0.1) &&
            entry === compositor.owner
          )
            compositor.hitSounds.refreshTimes(true);
          entry.hitScores.frame(
            local,
            entry.source?.kind !== "preview" &&
              entry.settings.get("lightshowMode") !== "full-lightshow",
          );
          if (!compositor.gpu.prepare(entry.player, local, w, h)) continue;
          prepared.add(entry);
          entry.time = local;
          compositor.diagnostics.prepared++;
        }
        const camera = view.camera || { mode: "pov" };
        compositor.gpu.render(
          entry.player,
          compositor.targets.get(view.id)!,
          local,
          x,
          y,
          w,
          h,
          view.renderScale || entry.settings.num("pixelRatio"),
          camera.mode === "free",
          camera.mode === "raw",
          camera.px || 0,
          camera.py ?? 1.7,
          camera.pz ?? -2,
          camera.ry || 0,
          camera.rx || 0,
          camera.fov || (camera.mode === "free" ? 80 : 0),
        );
        entry.drawn = true;
        compositor.diagnostics.rendered++;
      }
      for (const entry of prepared) {
        if (entry.settings.get("showHud") && !entry.hud)
          entry.hud = new Hud(entry.guardedPlayer, entry.settings, {
            headless: true,
          });
        entry.hud?.update({
          session: true,
          preview: entry.source?.kind === "preview",
          paused: !compositor.song.playing,
          finished: false,
        });
        const tick = entry.videoTick;
        entry.videoTick = null;
        tick?.();
        compositor.gpu.finish_player(entry.player);
      }
      compositor.gpu.present();
    }
    compositor.diagnostics.cpuMs = performance.now() - cpuStart;
    compositor.diagnostics.frameCount =
      (compositor.diagnostics.frameCount || 0) + 1;
    compositor.page.audioBlocked = !(
      compositor.context.state === "running" ||
      !compositor.wantedPlaying ||
      !compositor.players.size
    );
    if (now - compositor.lastState >= 250) {
      compositor.lastState = now;
      const snapshot = state();
      compositor.diagnostics.state = snapshot;
      compositor.control.emit({ type: "replayx:state", state: snapshot });
      for (const type of [
        "beatkhana:replay-compositor-state",
        "beatkhana:multiview-state",
      ])
        compositor.control.emit({ type, ...snapshot });
      updateLabelStates(views);
    }
    if (
      compositor.config.scores.rateHz &&
      now - compositor.lastScore >= 1000 / compositor.config.scores.rateHz
    ) {
      compositor.lastScore = now;
      const scores = {
        players: [...compositor.players.values()].map((entry) => ({
          id: entry.id,
          playerId:
            (entry.source && "playerId" in entry.source
              ? entry.source.playerId
              : null) || null,
          platformIds: entry.spec.platformIds || [],
          score: scoreOf(entry),
          time: entry.time,
        })),
      };
      compositor.control.emit({ type: "replayx:scores", ...scores });
      compositor.control.emit({
        type: "beatkhana:multiview-scores",
        ...scores,
      });
    }
  } catch (error) {
    compositor.disposed = true;
    compositor.song.pause();
    report(error);
  } finally {
    pacer.next(frame, due);
  }
}
