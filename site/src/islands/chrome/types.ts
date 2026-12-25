// src/app/pkg's Player, as the chrome uses it
export interface ChromePlayer {
  replay_status(): string;
  timeline(): string;
  time_to_beat(t: number): number;
  beat_to_time(beat: number): number;
  object_span(): Float32Array;
  set_timeline_preview?(
    time: number,
    x: number,
    y: number,
    width: number,
    height: number,
    animated: boolean,
    speed: number,
    per_second: boolean,
    resolution: number,
  ): void;
  clear_timeline_preview?(): void;
  set_follow_360?(on: boolean): void;
}

export interface UiActions {
  loaded(): boolean;
  playing(): boolean;
  finished(): boolean;
  togglePlay(): void;
  restart(): void;
  seek(t: number): void;
  holdForScrub(pressed: boolean): void;
  currentTime(): number;
  duration(): number;
  setSpeed(rate: number): void;
  setVolume(volume: number): void;
  openFiles(files: File[]): void;
  copyUrl(withTime: boolean, withCamera: boolean): string;
  openInApp(): void;
  previous(): void;
  next(): void;
  // the random replay at the end
  openScore(id: string, countWatch: boolean): void;
  randomLoaded(): boolean;
  playlistActive(): boolean;
  // back to the map preview a replay was opened from
  backToPreview(): void;
  // the start page in place
  home(event: MouseEvent): void;
}

// src/app/settings/settings.ts's store as the chrome uses it
export interface ChromeSettings {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  num(key: string): number;
  sync(key?: string | null): void;
  onChange(
    listener: (settings: Record<string, unknown>, key: string | null) => void,
  ): void;
  shouldLoopReplays(): boolean;
  exportFile(): void;
  importText(text: string): void;
}

// The engine package's rules the chrome's states run; the server renders without them.
export type ChromeRules = Pick<
  typeof import("../../app/pkg/bsr_web.js"),
  | "format_seconds"
  | "timeline_hover"
  | "wheel_seek_time"
  | "info_cards"
  | "replay_map_hash"
  | "map_outdated"
>;

export type Notify = (
  text: string,
  icon: string,
  link?: NoteLink | null,
  note?: string,
) => void;

export interface NoteLink {
  text: string;
  href: string;
}
