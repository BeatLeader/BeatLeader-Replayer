// Hit sounds: the game's cut sounds (crates/bsr-shell-play's hitplan) scheduled on WebAudio.

import {
  SOUNDS,
  type GameClips,
  type Envelope,
  parseClips,
  HIT,
  base64ToBytes,
  bytesToBase64,
  readEnvelopes,
  stopNodes,
} from "./hit-sound-clips.ts";
import {
  hit_miss_curve,
  hit_plan_real,
  hit_plan_static,
  hit_real_start,
  hit_sound_rules,
  type HitSoundRules,
} from "../pkg/bsr_web.js";
import { decodeAudio } from "./decode.ts";
import { inflateAll } from "../load/pack.ts";
import { dataUrl } from "../net/net.ts";
import DATA from "../../../../shared/data.json" with { type: "json" };
import * as boot from "../boot-pkg.ts";
import { volumeLevels } from "./volume.ts";

// the game's clips over the Click's level (the recorded game's hit / music balance)
const GAME_GAIN = 1;
export const HIT_SOUND_GAIN = 0.3;
const POLL_MS = 10;
// Chrome may fire a hidden tab's timers only once a second when no audio is heard
const LOOKAHEAD = 0.3;
const LOOKAHEAD_HIDDEN = 1.6;
const MOVE_TOLERANCE = 0.0002;
// the audio thread may be rendering a sound this close to its start already
const MIN_AHEAD = 0.015;
const LOG_SIZE = 400;

const PLANNED = 9;
const TIME = 0;
const LEAD = 1;
const PITCH = 2;
const MULTIPLIER = 3;
const SHORT = 4;
const RESULT = 5;
const DELIVERED = 6;
const CLIP = 7;
const BAD_CLIP = 8;
const GOOD = 1;
const BAD = 2;
const MISS = 3;

export interface HitSoundsPlayer {
  cut_sounds(): Float32Array | undefined;
  hit_times(real: boolean): Float32Array | undefined;
  cut_sound_envelopes(): Float32Array | undefined;
}

interface HitSoundsSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  num(key: string): number;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

export interface HitSoundsClock {
  time(): number;
  speed(): number;
  playing(): boolean;
  contextTimeAt(songTime: number): number | null;
  voice(): unknown;
}

// Where sounds go: a context, the bus they join and the context time of a song time.
export interface HitSoundOutput {
  context: BaseAudioContext;
  gain: AudioNode;
  at(songTime: number): number | null;
}

interface Sound {
  nodes: AudioNode[];
  out: AudioNode;
  clipName: string;
  badName: string;
}

interface Pending {
  i: number;
  t: number;
  h: number;
  when: number;
  nodes: AudioNode[];
}

const $ = (id: string) => document.getElementById(id);

export class HitSounds {
  readonly player: HitSoundsPlayer;
  readonly settings: HitSoundsSettings;
  readonly context: AudioContext;
  readonly clock: HitSoundsClock;
  readonly gain: GainNode;
  readonly log: unknown[][] = [];
  readonly #live: HitSoundOutput;
  #choice = "click";
  #buffer: AudioBuffer | null = null;
  #hit = SOUNDS.click.hit;
  #level = 1;
  #rules: HitSoundRules | null = null;
  #bufferSerial = 0;
  #game: GameClips | null = null;
  #gameLoad: Promise<GameClips | null> | null = null;
  #times: Float32Array | null = null;
  #plan: Float64Array | null = null;
  #envelopes: (Envelope | null)[] = [];
  #realClips: Uint32Array | null = null;
  #real = false;
  #timesKey: unknown = "";
  #next = 0;
  #pending: Pending[] = [];
  #done = -Infinity;
  #under: string | null = null;
  #voice: unknown = null;
  #seekReset = true;

  constructor(
    player: HitSoundsPlayer,
    settings: HitSoundsSettings,
    context: AudioContext,
    clock: HitSoundsClock,
  ) {
    this.player = player;
    this.settings = settings;
    this.context = context;
    this.clock = clock;
    this.gain = context.createGain();
    this.gain.connect(context.destination);
    this.#live = {
      context,
      gain: this.gain,
      at: (time) => clock.contextTimeAt(time),
    };
    const volume = () =>
      settings.get("lightshowMode") === "full-lightshow"
        ? 0
        : volumeLevels(boot, (k) => settings.get(k)).hit;
    this.setVolume(volume());
    settings.onChange((_, key) => {
      if (
        key === null ||
        key === "volume" ||
        key === "hitSoundMix" ||
        key === "lightshowMode"
      )
        this.setVolume(volume());
      if (key === null || key === "realHitsounds") this.refreshTimes(true);
      if (
        key === null ||
        key === "hitSoundChoice" ||
        key === "hitSound" ||
        key === "badCutSound"
      )
        this.refreshBuffer();
    });
    this.refreshBuffer();
    this.setupPicker();
    setInterval(() => this.plan(), POLL_MS);
    // a tab going hidden: planned at once (its next timer may come a second later)
    document.addEventListener("visibilitychange", () => this.plan());
  }

  setVolume(v: number) {
    this.gain.gain.value = v * HIT_SOUND_GAIN;
  }

  loadGame(): Promise<GameClips | null> {
    this.#gameLoad ??= inflateAll(dataUrl(DATA.sfx))
      .then(
        (bytes: Uint8Array) => (this.#game = parseClips(this.context, bytes)),
      )
      .catch((e: unknown) => {
        console.warn("game clips", e);
        this.#gameLoad = null;
        return null;
      });
    return this.#gameLoad;
  }

  async refreshBuffer() {
    const choice = (this.settings.get("hitSoundChoice") as string) || "click";
    const custom = this.settings.get("hitSound") as string;
    const serial = ++this.#bufferSerial;
    try {
      let buffer: AudioBuffer | null = null;
      let hit = HIT;
      let level = choice === "game" ? GAME_GAIN : 1;
      if (choice === "game" || this.settings.get("badCutSound") === "game")
        await this.loadGame();
      if (choice === "custom") {
        if (custom)
          buffer = await decodeAudio(this.context, base64ToBytes(custom));
      } else if (choice !== "game") {
        const sound = SOUNDS[choice] || SOUNDS.click;
        buffer = await decodeAudio(
          this.context,
          new Uint8Array(await (await fetch(sound.url)).arrayBuffer()),
        );
        hit = sound.hit;
        level = 10 ** (sound.db / 20);
      }
      if (serial === this.#bufferSerial) {
        this.#choice = choice;
        this.#buffer = buffer;
        this.#hit = hit;
        this.#level = level;
        this.refreshTimes(true);
      }
    } catch (error) {
      console.warn("hit sound", error);
      if (choice === "custom" && custom && serial === this.#bufferSerial)
        this.settings.set("hitSound", "");
    }
  }

  setupPicker() {
    const select = $("hitSoundChoice");
    const row = $("customHitSoundRow");
    const button = $("hitsoundsButton");
    const picker = $("hitSoundPicker") as HTMLInputElement | null;
    if (!select || !row || !button || !picker) return;
    let previous = (this.settings.get("hitSoundChoice") as string) || "click";
    const show = () => {
      const name = (this.settings.get("hitsoundName") as string) || "";
      button.textContent =
        name.length && this.settings.get("hitSound") ? name : "Choose file";
      row.style.display =
        this.settings.get("hitSoundChoice") === "custom" ? "" : "none";
    };
    button.addEventListener("click", () => picker.click());
    picker.addEventListener("cancel", () => {
      if (
        !this.settings.get("hitSound") &&
        this.settings.get("hitSoundChoice") === "custom"
      ) {
        this.settings.set("hitSoundChoice", previous);
        show();
      }
    });
    picker.addEventListener("input", async () => {
      const file = picker.files && picker.files[0];
      picker.value = "";
      if (!file) return;
      const bytes = new Uint8Array(await file.arrayBuffer());
      this.settings.settings.hitsoundName = file.name;
      this.settings.set("hitSound", bytesToBase64(bytes));
      show();
    });
    // the settings panel island has the choice in the settings before this listener runs
    select.addEventListener("change", () => {
      const choice = this.settings.get("hitSoundChoice") as string;
      if (choice === "custom" && !this.settings.get("hitSound")) picker.click();
      if (choice !== "custom") previous = choice;
      show();
    });
    show();
  }

  reset() {
    this.#cancel();
    this.#times = null;
    this.#plan = null;
    this.#realClips = null;
    this.#timesKey = "";
    this.#next = 0;
    this.#done = -Infinity;
    this.#seekReset = true;
  }

  refreshTimes(force: boolean, key: unknown = this.#timesKey) {
    const real = !!this.settings.get("realHitsounds");
    if (!force && real === this.#real && key === this.#timesKey && this.#times)
      return;
    const changed = real !== this.#real || !this.#times;
    this.#real = real;
    this.#timesKey = key;
    const game = this.#choice === "game";
    // the guarded player answers undefined once the device is lost
    const fresh = real ? this.player.hit_times(true) : this.player.cut_sounds();
    if (!fresh) {
      this.#times = null;
      return;
    }
    if (real) {
      this.#times = fresh;
      this.#plan = null;
      this.#realClips = hit_plan_real(fresh);
    } else {
      const plan = hit_plan_static(
        fresh,
        this.#hit,
        game,
        this.settings.get("badCutSound") === "game",
      );
      const n = plan.length / PLANNED;
      this.#times = Float32Array.from(
        { length: n },
        (_, i) => plan[i * PLANNED + TIME],
      );
      this.#plan = plan;
      this.#envelopes = game
        ? readEnvelopes(
            this.player.cut_sound_envelopes() ?? new Float32Array(0),
            n,
          )
        : [];
      this.#realClips = null;
    }
    this.#replan();
    if (changed) this.resync();
  }

  // beatSeekReset (a seek or restart): the notes passed before it stay silent
  resync() {
    this.#seekReset = true;
  }

  #ruleSet(): HitSoundRules {
    this.#rules ??= hit_sound_rules();
    return this.#rules;
  }

  #ready(): boolean {
    const badGame = this.settings.get("badCutSound") === "game";
    if ((this.#choice === "game" || badGame) && !this.#game) return false;
    return this.#choice === "game" || !!this.#buffer;
  }

  #soundDelay(): number {
    return this.settings.num("soundDelay") || 0;
  }

  #soundTime(i: number, speed: number): number {
    const time = this.#times![i];
    return this.#real
      ? time - this.#soundDelay()
      : time - this.#plan![i * PLANNED + LEAD] * speed;
  }

  #firstAfter(time: number, after = false): number {
    const times = this.#times!;
    let lo = 0;
    let hi = times.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (after ? times[mid] <= time : times[mid] < time) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  #cancel() {
    const now = this.context.currentTime;
    let from: number | null = null;
    for (const pending of this.#pending) {
      if (pending.when > now + MIN_AHEAD) {
        stopNodes(pending.nodes);
        if (from === null || pending.i < from) from = pending.i;
      } else {
        this.#done = Math.max(this.#done, pending.t);
      }
    }
    this.#pending = [];
    if (from !== null) this.#next = Math.min(this.#next, from);
  }

  #replan() {
    this.#cancel();
    if (!this.#times) return;
    if (isFinite(this.#done)) this.#next = this.#firstAfter(this.#done, true);
    else this.#seekReset = true;
  }

  plan() {
    const times = this.#times;
    if (!times || !this.#ready()) return;
    if (!this.clock.playing()) {
      if (this.#pending.length) this.#cancel();
      this.#under = null;
      return;
    }
    const now = this.clock.time();
    const speed = this.clock.speed();
    const ctxNow = this.context.currentTime;
    const rules = this.#ruleSet();
    const window = this.#real ? rules.real_window : rules.static_window * speed;
    let skipPassed = false;
    if (this.#seekReset) {
      this.#seekReset = false;
      this.#cancel();
      // the notes before now stay silent (a note within the window still sounds)
      this.#next = this.#firstAfter(
        this.#real
          ? now + this.#soundDelay()
          : now - window + (this.#hit / rules.pitch_max) * speed,
      );
      this.#done = -Infinity;
      skipPassed = true;
    }
    const under = `${speed}|${this.#real ? this.#soundDelay() : 0}`;
    const voice = this.clock.voice();
    if (under !== this.#under || voice !== this.#voice) {
      this.#under = under;
      this.#voice = voice;
      this.#replan();
    }
    const keep: Pending[] = [];
    for (const pending of this.#pending) {
      if (pending.when <= ctxNow + MIN_AHEAD) {
        this.#done = Math.max(this.#done, pending.t);
        continue;
      }
      const w = this.clock.contextTimeAt(pending.h);
      if (w !== null && Math.abs(w - pending.when) <= MOVE_TOLERANCE) {
        keep.push(pending);
        continue;
      }
      stopNodes(pending.nodes);
      this.#next = Math.min(this.#next, pending.i);
    }
    this.#pending = keep;
    const horizon = ctxNow + (document.hidden ? LOOKAHEAD_HIDDEN : LOOKAHEAD);
    for (let i = this.#next; i < times.length; i++) {
      if (this.#pending.some((p) => p.i === i)) {
        this.#next = i + 1;
        continue;
      }
      const h = this.#soundTime(i, speed);
      const when = this.clock.contextTimeAt(h);
      if (when === null) break;
      if (when > horizon) break;
      this.#next = i + 1;
      if (when >= ctxNow) {
        this.#start(i, h, when, ctxNow, 0);
        continue;
      }
      const late = now - h;
      if (late < window) {
        this.#start(i, h, ctxNow, ctxNow, late);
      } else if (!this.#real && !skipPassed) {
        skipPassed = true;
        this.#start(i, h, ctxNow, ctxNow, late);
      } else {
        this.#done = Math.max(this.#done, times[i]);
      }
    }
  }

  #clipOf(i: number): [AudioBuffer | null, string] {
    if (this.#choice !== "game") return [this.#buffer, ""];
    const clip = this.#real
      ? this.#game!.long[this.#realClips![i]]
      : this.#game![this.#plan![i * PLANNED + SHORT] ? "short" : "long"][
          this.#plan![i * PLANNED + CLIP]
        ];
    return [clip.buffer, clip.name];
  }

  // The sounds from `from` to `until` (song times) on `output` at `speed`, as played from `from` after a seek: the
  // returned function starts those due in [start, end) of the output's time (a context renders the nodes it holds).
  async mixer(
    output: HitSoundOutput,
    from: number,
    until: number,
    speed: number,
  ): Promise<(start: number, end: number) => number> {
    if (this.#choice === "game" || this.settings.get("badCutSound") === "game")
      await this.loadGame();
    this.refreshTimes(true);
    this.resync();
    const times = this.#times;
    if (!times || !this.#ready()) return () => 0;
    const rules = this.#ruleSet();
    const window = this.#real ? rules.real_window : rules.static_window * speed;
    const due: [number, number, number][] = [];
    for (
      let i = this.#firstAfter(
        this.#real
          ? from + this.#soundDelay()
          : from - window + (this.#hit / rules.pitch_max) * speed,
      );
      i < times.length && times[i] <= until + 1;
      i++
    ) {
      const h = this.#soundTime(i, speed);
      const when = output.at(h);
      if (when === null || h > until) continue;
      if (when < 0 && from - h >= window) continue;
      due.push([i, h, Math.max(0, when)]);
    }
    return (start, end) => {
      let count = 0;
      for (const [i, h, when] of due)
        if (when >= start && when < end && this.#sound(output, i, h, when, 0))
          count++;
      return count;
    };
  }

  #start(i: number, h: number, when: number, ctxNow: number, late: number) {
    const sound = this.#sound(this.#live, i, h, when, ctxNow);
    if (!sound) return;
    const { nodes, out, clipName, badName } = sound;
    const planned = this.#real ? null : i * PLANNED;
    const time = this.#times![i];
    if (when > ctxNow + MIN_AHEAD)
      this.#pending.push({
        i,
        t: time,
        h,
        when,
        nodes: out !== this.gain ? nodes.concat([out]) : nodes,
      });
    else this.#done = Math.max(this.#done, time);
    this.log.push([
      i,
      +h.toFixed(4),
      +when.toFixed(5),
      +ctxNow.toFixed(5),
      +late.toFixed(4),
      this.#real,
      planned !== null ? +this.#plan![planned + PITCH].toFixed(4) : 1,
      planned !== null ? this.#plan![planned + MULTIPLIER] : 1,
      clipName,
      badName,
    ]);
    if (this.log.length > LOG_SIZE) this.log.shift();
  }

  #sound(
    output: HitSoundOutput,
    i: number,
    h: number,
    when: number,
    ctxNow: number,
  ): Sound | null {
    const { context } = output;
    const [buffer, clipName] = this.#clipOf(i);
    if (!buffer) return null;
    const node = context.createBufferSource();
    node.buffer = buffer;
    const planned = this.#real
      ? null
      : this.#plan!.subarray(i * PLANNED, (i + 1) * PLANNED);
    const nodes: AudioNode[] = [node];
    let out: AudioNode = output.gain;
    let stopAt: number | null = null;
    let badName = "";
    if (planned) {
      const { swap_latency: swapLatency, bad_gain: badGain } = this.#ruleSet();
      const game = this.#choice === "game";
      const base = planned[MULTIPLIER] * this.#level;
      const pitch = planned[PITCH];
      const result = planned[RESULT];
      const delivered = planned[DELIVERED];
      node.playbackRate.value = pitch;
      const gain = context.createGain();
      gain.gain.value = base;
      gain.connect(output.gain);
      out = gain;
      // a late sound starts whole
      const noteAt = when + planned[LEAD];
      const env = this.#envelopes[i];
      if (game && env) {
        // the before-cut volume per replay frame (one mixer update late), then a good cut's level from the delivery
        let first = true;
        for (let k = 0; k < env.t.length; k++) {
          const c = output.at(env.t[k]);
          if (c === null) continue;
          const v = base * env.v[k];
          if (first || c + swapLatency <= when) {
            gain.gain.setValueAtTime(v, Math.max(ctxNow, when));
            first = false;
          } else {
            gain.gain.setValueAtTime(v, c + swapLatency);
          }
        }
        if ((result === GOOD || result === BAD) && isFinite(delivered)) {
          const c = output.at(delivered);
          if (c !== null)
            gain.gain.setValueAtTime(base, Math.max(ctxNow, c + swapLatency));
        }
      } else if (result === MISS) {
        const length = (buffer.duration - this.#hit) / pitch;
        if (length > 0.01) {
          try {
            gain.gain.setValueCurveAtTime(
              hit_miss_curve(length).map((v) => v * base),
              Math.max(noteAt, ctxNow),
              length,
            );
          } catch (e) {}
        }
      }
      if (result === BAD && isFinite(delivered)) {
        const at = output.at(delivered);
        if (at !== null) {
          if (this.settings.get("badCutSound") === "game") {
            // the hit stops, a BadCut clip starts at the sound's pitch
            const swap = Math.max(at + swapLatency, ctxNow);
            stopAt = Math.max(swap, when);
            const badClip = planned[BAD_CLIP];
            if (badClip >= 0 && this.#game) {
              const clip = this.#game.bad[badClip];
              const b = context.createBufferSource();
              b.buffer = clip.buffer;
              b.playbackRate.value = pitch;
              const gain = context.createGain();
              gain.gain.value = badGain;
              b.connect(gain);
              gain.connect(output.gain);
              b.start(swap);
              b.onended = () => (b.disconnect(), gain.disconnect());
              nodes.push(b);
              badName = clip.name;
            }
          } else {
            stopAt = Math.max(at, when);
          }
        }
      }
      node.onended = () => gain.disconnect();
    } else if (this.#level !== 1) {
      const gain = context.createGain();
      gain.gain.value = this.#level;
      gain.connect(output.gain);
      out = gain;
    }
    node.connect(out);
    // realHitsounds: the hit a fixed lead after `when`
    let at = when;
    let offset = 0;
    if (this.#real) {
      const [delay, fileOffset] = hit_real_start(this.#hit);
      at = when + delay;
      offset = fileOffset;
    }
    node.start(at, offset);
    // stop() only after start()
    if (stopAt !== null) node.stop(stopAt);
    if (!planned)
      node.onended = () => (
        node.disconnect(),
        out !== output.gain && out.disconnect()
      );
    return { nodes, out, clipName, badName };
  }
}
