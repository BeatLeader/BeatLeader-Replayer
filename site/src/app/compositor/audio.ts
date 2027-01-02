// The compositor's one music clock: the audio owner's song, its offset and live hold.
import { autoOwner, liveBounds, LIVE_HOLD } from "./protocol.ts";
import { waitsForPlayers } from "./live-start.ts";
import { replay_speed } from "../pkg/bsr_web.js";
import { errorText } from "./errors.ts";
import type { Entry } from "./entry.ts";
import { compositor } from "./state.ts";
import { mapHash } from "./status.ts";

// Within this many seconds of the shared live target the song plays at its rate; further off it leans toward it
const DRIFT_DEADBAND = 0.08;
const DRIFT_GAIN = 0.1;
const MAX_LEAN = 0.05;
// Further behind the target than this, following seeks to it instead of leaning
const CATCH_UP = 2;

export function clock(): number {
  if (compositor.preroll)
    return Math.max(
      0,
      compositor.preroll.time +
        (compositor.wantedPlaying && !compositor.held
          ? (compositor.context.currentTime - compositor.preroll.at) *
            compositor.baseRate
          : 0),
    );
  return compositor.started
    ? Math.max(
        0,
        compositor.song.currentTime() - (compositor.owner?.offset || 0),
      )
    : compositor.pendingTime;
}
// No negative offset ever reaches an AudioBufferSource or media element: the context clock runs silently until the song begins.
export function startSong(localTime: number) {
  if (localTime < 0) {
    compositor.song.pause();
    compositor.song.seek(0);
    compositor.preroll = {
      time: localTime - (compositor.owner?.offset || 0),
      at: compositor.context.currentTime,
    };
    compositor.context.resume().catch(() => {});
  } else {
    compositor.preroll = null;
    compositor.song.start(localTime);
    if (!compositor.wantedPlaying || compositor.held) compositor.song.pause();
  }
}
export function seekClock(time: number) {
  compositor.pendingTime = time;
  if (!compositor.started) return;
  const local = time + (compositor.owner?.offset || 0);
  if (local < 0 || compositor.preroll) startSong(local);
  else compositor.song.seek(local);
}

function chooseOwner(): Entry | null {
  if (compositor.config.audio !== undefined && compositor.config.audio !== null)
    return compositor.players.get(compositor.config.audio) || null;
  const usable = compositor.config.players
    .map((p) => compositor.players.get(p.id))
    .filter((p): p is Entry => !!p?.source && !p.error);
  return autoOwner(usable, compositor.owner, mapHash);
}

export function syncAudio() {
  const selected = chooseOwner();
  if (compositor.owner !== selected) {
    compositor.pendingTime = clock();
    compositor.owner = selected;
    compositor.preroll = null;
    if (compositor.owner?.live) compositor.following = true;
    compositor.audioKey = null;
    compositor.audioSerial++;
    compositor.started = false;
    compositor.liveAnchored = false;
    compositor.song.release();
    compositor.hitSounds.refreshTimes(true);
  }
  compositor.gathering = false;
  if (!compositor.owner?.ready || !compositor.owner.descriptor) return;
  const key = `${compositor.owner.id}:${compositor.owner.loadToken}`;
  if (key === compositor.audioKey) return;
  if (gathering(compositor.owner)) {
    compositor.gathering = true;
    return;
  }
  if (
    !compositor.owner.live &&
    [...compositor.players.values()].some(
      (p) => p.source && !p.ready && !p.error,
    )
  )
    return;
  compositor.audioKey = key;
  const serial = ++compositor.audioSerial;
  const descriptor = compositor.owner.descriptor;
  // the single viewer's rule: the recorded practice speed, else the SS / FS / SF modifier's, else 1
  if (compositor.rateOverride === null)
    compositor.baseRate = Math.max(
      0.01,
      Math.min(
        2,
        replay_speed(
          compositor.owner.info?.replay?.speed,
          String(compositor.owner.info?.replay?.modifiers || ""),
        ),
      ),
    );
  compositor.loadingAudio = true;
  compositor.started = false;
  compositor.liveAnchored = false;
  compositor.song.release();
  const load = descriptor.silent
    ? compositor.song.noSong()
    : descriptor.url
      ? compositor.song.load(descriptor.url, {
          whole: true,
          duration: descriptor.duration,
        })
      : compositor.song.loadBytes(descriptor.bytes!, { whole: true });
  Promise.resolve(load).then(
    () => {
      if (
        serial !== compositor.audioSerial ||
        compositor.disposed ||
        !compositor.owner
      )
        return;
      compositor.loadingAudio = false;
      compositor.owner.duration =
        compositor.song.duration || compositor.owner.duration;
      for (const entry of compositor.players.values())
        if (mapHash(entry) === mapHash(compositor.owner))
          entry.duration = compositor.song.duration || entry.duration;
      const live = compositor.owner.live;
      const at =
        live && compositor.following
          ? liveTarget(compositor.owner) + compositor.owner.offset
          : compositor.pendingTime + compositor.owner.offset;
      compositor.pendingTime = Math.max(0, at - compositor.owner.offset);
      // Following a live stream leans the rate a percent or two most of the time: the decoded copy resamples it, where
      // the <audio> element's pitch-keeping stretch is audible on music
      compositor.song.setPitchCompensation(!live, 0);
      compositor.song.setSpeed(compositor.baseRate);
      compositor.song.setVolume(
        compositor.config.audio === null ? 0 : compositor.volume,
      );
      startSong(at);
      compositor.started = true;
      compositor.liveAnchored = !!compositor.owner.live;
      if (!compositor.wantedPlaying) compositor.song.pause();
      compositor.hitSounds.refreshTimes(true);
      compositor.hitSounds.resync();
    },
    (error) => {
      if (serial === compositor.audioSerial) {
        compositor.loadingAudio = false;
        compositor.owner?.fail(`song: ${errorText(error)}`);
      }
    },
  );
}

// The live players on the owner's map that have loaded.
function liveOnMap(owner: Entry): Entry[] {
  const map = mapHash(owner);
  return [...compositor.players.values()].filter(
    (p) => p.ready && p.live && mapHash(p) === map,
  );
}

// The compositor time all of the owner's map's streams can play now; the owner's edge less its delay before any stream.
function liveTarget(owner: Entry): number {
  const live = owner.live!;
  const { target } = liveBounds(liveOnMap(owner), performance.now() / 1000);
  const fallback = (live.edge || 0) - live.delay - owner.offset;
  return Math.max((live.first || 0) - owner.offset, target ?? fallback, 0);
}

function gathering(owner: Entry): boolean {
  if (!owner.live) return false;
  const others = [...compositor.players.values()]
    .filter((p) => p !== owner && p.live && p.source && !p.error)
    .map((p) => ({
      ready: p.ready,
      offset: p.offset,
      live: p.live,
      map: mapHash(p),
    }));
  return waitsForPlayers(
    {
      map: mapHash(owner),
      first: owner.live.first || 0,
      waitedMs: performance.now() - owner.readyAt,
    },
    others,
    compositor.config.liveStart,
  );
}

export function goLive() {
  compositor.following = true;
  compositor.wantedPlaying = true;
  const owner = compositor.owner;
  if (
    owner?.live &&
    owner.live.edge !== null &&
    owner.live.edge !== undefined
  ) {
    const at = liveTarget(owner) + owner.offset;
    compositor.pendingTime = Math.max(0, at - owner.offset);
    if (compositor.started) compositor.song.seek(at);
  }
  compositor.hitSounds.resync();
}

export function liveClock() {
  compositor.held = false;
  if (
    !compositor.owner?.live ||
    !compositor.started ||
    !compositor.liveAnchored
  )
    return;
  const { active, edge, delay, end, target } = liveBounds(
    liveOnMap(compositor.owner),
    performance.now() / 1000,
  );
  let time = clock();
  if (!active.length) {
    compositor.held = end === null;
    if (compositor.held || !compositor.wantedPlaying || time >= end!) {
      if (compositor.song.playing) compositor.song.pause();
    } else {
      if (compositor.song.speed !== compositor.baseRate)
        compositor.song.setSpeed(compositor.baseRate);
      if (!compositor.song.playing) compositor.song.resume();
    }
    return;
  }
  if (
    compositor.following &&
    (time > edge! + 0.05 || target! - time > CATCH_UP)
  ) {
    compositor.song.seek(Math.max(0, target!) + compositor.owner.offset);
    time = clock();
    compositor.hitSounds.resync();
  }
  compositor.held =
    time >= edge! - LIVE_HOLD ||
    active.some((entry) => {
      let paused = false;
      for (const event of entry.live!.pauseEvents || []) {
        if (event.timeSeconds > time + entry.offset + 0.02) break;
        paused = event.paused;
      }
      return paused;
    });
  if (compositor.held || !compositor.wantedPlaying) {
    if (compositor.song.playing) compositor.song.pause();
  } else if (compositor.wantedPlaying) {
    // After a hold, play again once the buffer is back: up to the target while following
    const refilled = compositor.following
      ? target!
      : edge! - Math.min(delay, 0.5);
    if (!compositor.song.playing && time > refilled) {
      compositor.held = true;
      return;
    }
    if (!compositor.song.playing) compositor.song.resume();
    // Drift is absorbed by leaning the rate a few percent; only a large lag or going live seeks.
    const drift = target! - time;
    compositor.song.setSpeed(
      compositor.following && Math.abs(drift) > DRIFT_DEADBAND
        ? compositor.baseRate *
            (1 + Math.max(-MAX_LEAN, Math.min(MAX_LEAN, drift * DRIFT_GAIN)))
        : compositor.baseRate,
    );
  }
}
