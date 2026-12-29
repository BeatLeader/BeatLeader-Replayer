// The state and scores the compositor reports to its embedder.
import { visibleViews } from "./layout.ts";
import type { Entry } from "./entry.ts";
import { clock } from "./audio.ts";
import { compositor } from "./state.ts";

export function mapHash(entry: Entry | null | undefined): string {
  return (
    entry?.info?.replay?.hash?.toLowerCase() || entry?.loader?.mapHash || ""
  );
}
export function duration(): number {
  return Math.max(
    0,
    ...[...compositor.players.values()].map((p) =>
      Math.max(0, p.duration - p.offset),
    ),
  );
}
function countTo(times: number[], time: number): number {
  let low = 0,
    high = times.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (times[middle] <= time) low = middle + 1;
    else high = middle;
  }
  return low;
}
const SCORE_KEYS = [
  "score",
  "maxScore",
  "multiplier",
  "multiplierProgress",
  "combo",
  "maxCombo",
  "mistakes",
  "accuracy",
  "energy",
  "fullComboAccuracy",
];
export function scoreOf(entry: Entry): Record<string, number> | null {
  if (!entry.ready || !entry.drawn) return null;
  const values = entry.player.score_hud();
  if (!values.length) return null;
  const score: Record<string, number> = Object.fromEntries(
    SCORE_KEYS.map((key, i) => [key, values[i]]),
  );
  const marks = entry.marks();
  if (!marks) return score;
  const base = entry.scoreBase() || {};
  const misses = countTo(marks.miss, entry.time),
    badCuts = countTo(marks.badCut, entry.time);
  return {
    ...score,
    maxCombo: Math.max(score.maxCombo, base.maxCombo || 0),
    notesMissed: misses + (base.notesMissed || 0),
    badCuts: badCuts + (base.badCuts || 0),
    bombHits: countTo(marks.bomb, entry.time) + (base.bombHits || 0),
    wallHits: countTo(marks.wall, entry.time) + (base.wallHits || 0),
    goodCuts: countTo(marks.notes, entry.time) - misses - badCuts,
    songPosition: entry.time,
  };
}
// The last frame played out: a TARF at its end, a TA recording after its end packet at its buffered edge.
export function ended(entry: Entry): boolean {
  if (!entry.ready || entry.source?.kind === "preview") return false;
  if (entry.live)
    return (
      !!entry.live.ended &&
      entry.live.edge !== null &&
      entry.time >= entry.live.edge - 0.05
    );
  return entry.duration > 0 && entry.time >= entry.duration - 0.05;
}
export function state() {
  return {
    compositor: true,
    ready:
      compositor.players.size > 0 &&
      [...compositor.players.values()].every((p) => p.ready || p.error) &&
      (!compositor.owner ||
        compositor.owner.error ||
        (compositor.started && !compositor.loadingAudio)),
    audioReady: compositor.started && !compositor.loadingAudio,
    playing:
      compositor.started &&
      (compositor.song.playing || !!compositor.preroll) &&
      compositor.wantedPlaying &&
      !compositor.held,
    time: clock(),
    duration: duration(),
    rate: compositor.baseRate,
    mapHash: mapHash(compositor.owner) || null,
    map: compositor.owner?.session
      ? {
          title: compositor.owner.session.songName || "",
          subtitle: compositor.owner.session.songSubName || "",
          author: compositor.owner.session.songAuthor || "",
          mapper: compositor.owner.session.mapper || "",
        }
      : null,
    beat: compositor.owner?.ready
      ? compositor.owner.player.time_to_beat(clock() + compositor.owner.offset)
      : 0,
    audio: compositor.owner?.id || null,
    muted: compositor.config.audio === null,
    audioBlocked: compositor.context.state !== "running",
    buffering: compositor.held,
    waitingForPlayers: compositor.gathering,
    players: [...compositor.players.values()].map((entry) => ({
      id: entry.id,
      platformIds: entry.spec.platformIds || [],
      playerId:
        (entry.source && "playerId" in entry.source
          ? entry.source.playerId
          : null) ||
        entry.info?.replay?.playerId ||
        entry.info?.replay?.playerID ||
        null,
      status: entry.error
        ? "error"
        : ended(entry)
          ? "ended"
          : entry.ready
            ? compositor.song.playing && entry.drawn
              ? "playing"
              : "ready"
            : entry.live?.status || "loading",
      error: entry.error || null,
      time: entry.time,
      duration: entry.duration,
      mapHash: mapHash(entry),
      environment: entry.pack || null,
      score: scoreOf(entry),
      sabers: entry.customModels.snapshot("saber"),
      notes: entry.customModels.snapshot("note"),
      walls: entry.customModels.snapshot("wall"),
    })),
    views: visibleViews().map((v) => ({
      id: v.id,
      player: v.player,
      rect: v.rect,
    })),
    diagnostics: {
      devices: compositor.gpu ? 1 : 0,
      audioTracks:
        compositor.audioKey &&
        compositor.config.audio !== null &&
        !compositor.owner?.descriptor?.silent
          ? 1
          : 0,
      targets: compositor.gpu?.target_count() || 0,
      prepared: compositor.diagnostics.prepared,
      rendered: compositor.diagnostics.rendered,
      frames: compositor.diagnostics.frameCount || 0,
      cpuMs: compositor.diagnostics.cpuMs || 0,
      assets: compositor.assets.stats(),
      gpuAssets: compositor.gpu
        ? JSON.parse(compositor.gpu.asset_stats())
        : null,
    },
  };
}
