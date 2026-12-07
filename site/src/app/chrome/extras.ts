// Playback extras: intro / outro skip, finish or loop at the end, the random replay at the end, media session.
import { currentUser, fetchWithLogin, getApiUrl } from "../net/net.ts";
import {
  IntroSkipState,
  PlaybackEnd,
  RandomCountdown,
  hotkey_seek_step,
  playback_end,
  random_due,
  random_score,
  random_score_url,
  type RandomScoreInfo,
} from "../pkg/bsr_web.js";

export interface ExtrasSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  shouldLoopReplays(): boolean;
}

export type SkipKind = "" | "intro" | "outro";

export interface IntroSkipView {
  kind: SkipKind;
}

interface IntroSkipActions {
  seek(t: number): void;
  currentTime(): number;
  playing(): boolean;
  duration(): number;
}

interface SpanSource {
  object_span(): Float32Array;
}

export class IntroSkip {
  readonly view: IntroSkipView;
  readonly #state = new IntroSkipState();
  readonly #player: SpanSource;
  readonly #settings: ExtrasSettings;
  readonly #actions: IntroSkipActions;

  constructor(
    player: SpanSource,
    settings: ExtrasSettings,
    actions: IntroSkipActions,
    notify: (text: string, icon: string) => void,
    view: IntroSkipView = { kind: "" },
  ) {
    this.#player = player;
    this.#settings = settings;
    this.#actions = actions;
    this.view = view;
    document.addEventListener("keydown", (event) => {
      if (
        event.keyCode !== 73 ||
        (event.target instanceof HTMLInputElement &&
          event.target.type === "text")
      )
        return;
      const notice = this.#state.notice();
      if (notice) {
        notify(notice.text, notice.icon);
        notice.free();
      }
      this.skip();
    });
    this.reset();
  }

  skip(): void {
    const to = this.#state.skip(Date.now());
    if (to !== undefined) this.#actions.seek(to);
    this.#show();
  }

  reset(): void {
    this.#state.reset();
    this.#show();
  }

  #show() {
    const kind = this.#state.kind as SkipKind;
    if (kind !== this.view.kind) this.view.kind = kind;
  }

  tick(time: number, duration: number): void {
    const state = this.#state;
    if (state.wants_map(duration))
      state.read_map(duration, this.#player.object_span());
    const s = this.#settings.settings;
    const to = state.tick(
      time,
      this.#actions.playing(),
      !!s.autoSkipIntro,
      !!s.autoSkipOutro,
      Date.now(),
    );
    if (to !== undefined) this.#actions.seek(to);
    this.#show();
  }
}

interface PauserActions {
  playing(): boolean;
  pause(): void;
  seek(t: number): void;
  finish(): void;
  currentTime(): number;
  duration(): number;
  failTime(): number;
}

// Checked by a 10 ms interval, not per animation frame: a hidden tab runs no frames and its replay must still end there.
export class Pauser {
  readonly #settings: ExtrasSettings;
  readonly #actions: PauserActions;

  constructor(settings: ExtrasSettings, actions: PauserActions) {
    this.#settings = settings;
    this.#actions = actions;
    document.addEventListener("visibilitychange", () => {
      if (
        settings.get("pauseOnUnfocus") &&
        document.visibilityState === "hidden" &&
        actions.playing()
      )
        actions.pause();
    });
    setInterval(() => this.check(), 10);
  }

  check(): void {
    const a = this.#actions;
    if (!a.playing()) return;
    const end = playback_end(
      a.currentTime(),
      a.duration(),
      a.failTime(),
      true,
      this.#settings.shouldLoopReplays(),
    );
    if (end === PlaybackEnd.Loop) a.seek(0);
    else if (end === PlaybackEnd.Finish) a.finish();
  }
}

export interface RandomReplayView {
  shown: boolean;
  cover: string;
  playerName: string;
  songName: string;
  href: string;
  countdown: string;
}

export const randomReplayView = (): RandomReplayView => ({
  shown: false,
  cover: "",
  playerName: "",
  songName: "",
  href: "#",
  countdown: "",
});

export interface RandomReplayActions {
  openScore(id: string, countWatch: boolean): void;
  loaded(): boolean;
  currentTime(): number;
  duration(): number;
  playlistActive(): boolean;
}

export class RandomReplay {
  readonly view: RandomReplayView;
  #score: RandomScoreInfo | null = null;
  #canceled = false;
  #loading = false;
  #interval: ReturnType<typeof setInterval> | null = null;
  readonly #countdown = new RandomCountdown();
  readonly #settings: ExtrasSettings;
  readonly #actions: RandomReplayActions;

  constructor(
    settings: ExtrasSettings,
    actions: RandomReplayActions,
    view: RandomReplayView = randomReplayView(),
  ) {
    this.#settings = settings;
    this.#actions = actions;
    this.view = view;
    setInterval(() => this.#tick(), 100);
    const source = document.getElementById(
      "randomScoreSource",
    ) as HTMLSelectElement | null;
    if (source) source.disabled = true;
    currentUser().then((data: { player?: unknown } | null) => {
      if (data && data.player) {
        if (source) source.disabled = false;
        return;
      }
      if (settings.get("randomScoreSource") !== "all")
        settings.set("randomScoreSource", "all");
    });
  }

  reroll(): void {
    this.#score = null;
    this.#countdown.restart_seconds();
    this.fetch();
  }

  cancel(): void {
    this.#canceled = true;
    this.#stopCountdown();
  }

  playNow(): boolean {
    if (!this.#score) return false;
    this.#play(this.#score, true);
    return true;
  }

  reset(): void {
    this.#canceled = false;
    this.#score = null;
    this.#stopCountdown();
  }

  #stopCountdown() {
    if (this.#interval) clearInterval(this.#interval);
    this.#interval = null;
    this.#countdown.stop();
    if (this.view.shown) this.view.shown = false;
  }

  #tick() {
    const values = this.#settings.settings;
    const a = this.#actions;
    const loaded = a.loaded();
    if (
      random_due(
        loaded,
        loaded ? a.currentTime() : 0,
        loaded ? a.duration() : 0,
        !!values.autoplayRandomScore,
        this.#settings.shouldLoopReplays(),
        this.#canceled,
        a.playlistActive(),
      )
    ) {
      this.fetch();
    } else if (this.view.shown) {
      this.#stopCountdown();
    }
  }

  // countWatch only when the viewer picked it (not the countdown or the media keys' next)
  #play(score: RandomScoreInfo, countWatch = false) {
    this.#score = null;
    this.#stopCountdown();
    this.#actions.openScore(score.id, countWatch);
  }

  fetch(instant = false): void {
    if (this.#score) {
      if (instant) return this.#play(this.#score);
      this.view.shown = true;
      if (!this.#interval) {
        this.#countdown.start();
        this.view.countdown = this.#countdown.text;
        this.#interval = setInterval(() => {
          const play = this.#countdown.tick();
          this.view.countdown = this.#countdown.text;
          if (play && this.#score) this.#play(this.#score);
        }, 1000);
      }
    } else if (!this.#loading) {
      this.#loading = true;
      const setting = this.#settings.get("randomScoreSource");
      const random = (fallback: boolean): Promise<string> =>
        fetchWithLogin(
          random_score_url(
            getApiUrl(),
            typeof setting === "string" ? setting : undefined,
            fallback,
          ),
        ).then((response: Response) =>
          response.ok
            ? response.text().then((text) => (JSON.parse(text), text))
            : Promise.reject(),
        );
      random(false)
        .catch(() => random(true))
        .then((text) => {
          const score = random_score(text);
          if (!score) throw new Error("random score: no song or player");
          this.#score = score;
          this.#loading = false;
          Object.assign(this.view, {
            shown: true,
            cover: score.cover,
            playerName: score.player,
            songName: score.song,
            href: `${location.pathname}?scoreId=${score.id}`,
          });
          if (instant) this.#play(score);
        })
        .catch(() => setTimeout(() => (this.#loading = false), 10000));
    }
  }
}

interface MediaActions {
  togglePlay(): void;
  seek(t: number): void;
  currentTime(): number;
  duration(): number;
  speed(): number;
  skipSeconds(): number;
  next(): void;
  previous(): void;
}

export class MediaSession {
  readonly #actions: MediaActions;

  constructor(actions: MediaActions) {
    this.#actions = actions;
    if (!("mediaSession" in navigator)) return;
    const ms = navigator.mediaSession;
    const set = (name: MediaSessionAction, fn: MediaSessionActionHandler) => {
      try {
        ms.setActionHandler(name, fn);
      } catch {
        // an action this browser does not know
      }
    };
    const step = () => hotkey_seek_step(actions.speed(), actions.skipSeconds());
    set("play", () => actions.togglePlay());
    set("pause", () => actions.togglePlay());
    set("seekbackward", () => actions.seek(actions.currentTime() - step()));
    set("seekforward", () => actions.seek(actions.currentTime() + step()));
    set("previoustrack", () => actions.previous());
    set("nexttrack", () => actions.next());
    set("seekto", (e) => actions.seek(e.seekTime!));
  }

  update(time: number, duration: number, playing: boolean): void {
    if (!("mediaSession" in navigator)) return;
    const state = playing ? "playing" : "paused";
    if (navigator.mediaSession.playbackState !== state)
      navigator.mediaSession.playbackState = state;
    const speed = this.#actions.speed();
    if (playing && speed > 0 && duration > 0) {
      try {
        navigator.mediaSession.setPositionState({
          duration,
          playbackRate: speed,
          position: Math.max(0, Math.min(time, duration)),
        });
      } catch {
        // a position the browser refuses
      }
    }
  }
}
