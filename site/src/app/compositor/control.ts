// The embedder's commands: configuration, transport, live and stop.
import type { CompositorConfig } from "./protocol.ts";
import type { Config, Transport } from "../embed/embed.ts";
import { defaults, type Values } from "../settings/settings.ts";
import { quality, visibleViews, updateLabels } from "./layout.ts";
import { Entry } from "./entry.ts";
import { clock, seekClock, syncAudio } from "./audio.ts";
import { compositor, type ConfigState } from "./state.ts";

export function playerSettings(id: string, values: Values) {
  const entry = compositor.players.get(id);
  if (!entry) throw new Error(`unknown compositor player ${id}`);
  const spec = {
    ...entry.spec,
    settings: { ...entry.spec.settings, ...values },
  };
  compositor.config.players = compositor.config.players.map((p) =>
    p.id === id ? spec : p,
  );
  entry.update(spec);
}

export function effectiveSettings(id?: string): Values {
  if (id === undefined)
    return { ...defaults(), ...quality(), ...compositor.config.settings };
  const entry = compositor.players.get(id);
  if (!entry) throw new Error(`unknown compositor player ${id}`);
  return { ...entry.settings.settings };
}

export async function configure(
  value:
    | Config
    | {
        compositor?: CompositorConfig;
        transport?: Transport;
        settings?: undefined;
        source?: undefined;
        showcase?: undefined;
        view?: undefined;
      },
) {
  if (value.source || value.showcase || value.view)
    throw new Error(
      "use compositor.players and compositor.views on the compositor page",
    );
  const patch: CompositorConfig = value.compositor || {};
  const previousTime = clock(),
    previousOffset = compositor.owner?.offset;
  const previousViews = JSON.stringify([
    compositor.config.views,
    compositor.config.layout,
    compositor.config.focus,
  ]);
  const next = {
    ...compositor.config,
    ...patch,
    settings: {
      ...compositor.config.settings,
      ...value.settings,
      ...patch.settings,
    },
  } as ConfigState;
  if (patch.players) {
    next.players = patch.players.map((p) => ({
      ...(compositor.config.players.find((old) => old.id === p.id) || {}),
      ...p,
    }));
    if (patch.views === undefined && compositor.config.views === null)
      next.views = null;
  }
  const ids = new Set(next.players.map((p) => p.id));
  for (const v of next.views || [])
    if (!ids.has(v.player))
      throw new Error(`view ${v.id} refers to missing player ${v.player}`);
  if (next.audio !== undefined && next.audio !== null && !ids.has(next.audio))
    throw new Error("audio must name a player or be null");
  const views =
    next.views || next.players.map((p) => ({ id: p.id, player: p.id }));
  if (next.focus && !views.some((v) => v.id === next.focus))
    throw new Error("focus must name a view or be null");
  Object.assign(compositor.config, next);
  for (const [id, entry] of compositor.players) {
    const spec = next.players.find((p) => p.id === id);
    const retry =
      entry.error &&
      patch.players?.some((p) => p.id === id && Object.hasOwn(p, "source"));
    if (
      !spec ||
      retry ||
      JSON.stringify(spec.source || null) !== entry.sourceKey
    ) {
      entry.dispose();
      compositor.players.delete(id);
    }
  }
  for (const spec of compositor.config.players) {
    const entry = compositor.players.get(spec.id);
    if (entry) entry.update(spec);
    else {
      const created = new Entry(spec);
      compositor.players.set(spec.id, created);
      created.open();
    }
  }
  const visible = visibleViews();
  const retained: number[] = [];
  for (const view of visible) {
    if (!compositor.targets.has(view.id))
      compositor.targets.set(view.id, compositor.nextTarget++);
    retained.push(compositor.targets.get(view.id)!);
  }
  for (const id of compositor.targets.keys())
    if (!visible.some((v) => v.id === id)) compositor.targets.delete(id);
  compositor.gpu!.retain(new Uint32Array(retained));
  if (
    previousViews !==
    JSON.stringify([
      compositor.config.views,
      compositor.config.layout,
      compositor.config.focus,
    ])
  )
    for (const entry of compositor.players.values())
      compositor.gpu!.release_targets(entry.player);
  updateLabels();
  if (
    compositor.started &&
    compositor.owner &&
    previousOffset !== compositor.owner.offset
  ) {
    seekClock(previousTime);
    compositor.hitSounds.resync();
  }
  syncAudio();
  if (value.transport || patch.transport)
    await transport({ ...value.transport, ...patch.transport });
}
export async function transport(value: Transport) {
  if (compositor.preroll)
    compositor.preroll = { time: clock(), at: compositor.context.currentTime };
  if (value.playing !== undefined) compositor.wantedPlaying = value.playing;
  if (value.rate !== undefined) {
    compositor.rateOverride = compositor.baseRate = value.rate;
    compositor.song.setSpeed(compositor.baseRate);
  }
  if (value.volume !== undefined) compositor.volume = value.volume;
  if (value.hitsoundVolume !== undefined)
    compositor.hitVolume = value.hitsoundVolume;
  if (value.time !== undefined) {
    compositor.pendingTime = value.time;
    compositor.following = false;
    if (compositor.started) seekClock(value.time);
    compositor.hitSounds.resync();
  }
  compositor.song.setVolume(
    compositor.config.audio === null ? 0 : compositor.volume,
  );
  compositor.audioSettings.setPage({
    ...compositor.config.settings,
    ...compositor.owner?.spec.settings,
    volume: compositor.config.audio === null ? 0 : 1,
    hitSoundMix: compositor.hitVolume,
  });
  if (compositor.started) {
    if (!compositor.wantedPlaying || compositor.held || compositor.preroll)
      compositor.song.pause();
    else compositor.song.resume();
  }
}

export function stop() {
  for (const entry of compositor.players.values()) entry.dispose();
  compositor.players.clear();
  compositor.owner = null;
  compositor.preroll = null;
  compositor.audioKey = null;
  compositor.audioSerial++;
  compositor.started = false;
  compositor.loadingAudio = false;
  compositor.pendingTime = 0;
  compositor.song.release();
  compositor.hitSounds.refreshTimes(true);
  compositor.config.players = [];
  compositor.config.views = null;
  compositor.config.focus = null;
  delete compositor.config.audio;
  compositor.following = true;
  compositor.gpu!.retain(new Uint32Array());
  compositor.page.labels = [];
}
