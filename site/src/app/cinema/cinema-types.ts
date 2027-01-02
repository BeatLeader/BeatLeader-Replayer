// What Cinema drives and reads: the engine's player, the settings, the load and the page's views.
import type { ExactVideo } from "./exact-video.ts";
import type { VideoSource } from "./video-source.ts";
import type { MapFiles } from "../library/custom-levels.ts";
import type { CinemaSync } from "../pkg/bsr_web.js";

export interface CinemaPlayer {
  map_cinema_capability(): string;
  map_extra_file(name: string): Uint8Array | undefined;
  set_cinema_env(json: string): void;
  set_cinema_screen(json: string): void;
  set_cinema_video_ready(ready: boolean): void;
  set_cinema_still(
    source: ImageBitmap | null,
    width: number,
    height: number,
  ): string | undefined;
  set_cinema_still_shown(on: boolean): void;
  set_cinema_brightness(brightness: number): void;
  cinema_still_ready(): boolean;
  cinema_video_texture(
    width: number,
    height: number,
  ): GPUTexture | null | undefined;
  cinema_gpu_device(): GPUDevice;
}

export interface CinemaSettings {
  get(key: string): unknown;
  num(key: string): number;
  set(key: string, value: unknown): void;
  onChange(listener: (settings: unknown, key: string | null) => void): void;
}

export interface CinemaLoad {
  loader: {
    localFiles?: MapFiles | null;
    folderUrl?: string | null;
    coverZips?: string[] | null;
  };
  scene?: string;
  replayInfo?: { hash?: string } | null;
}

export interface CinemaHooks {
  environment(scene: string | null): boolean;
  loadedScene(): string | null;
  cinemaMap(on: boolean): void;
  status(text: string): void;
}

export interface CinemaView {
  offsetMs: number;
  offsetNote: string;
}

// The video elements' hidden holder: detached elements stop presenting frames.
export interface CinemaLayer {
  holder: HTMLElement | null;
  notice: string | null;
}

export interface Capability {
  any?: boolean;
  played?: boolean;
}

export type Source =
  | { kind: "local"; names: string[] }
  | { kind: "youtube"; id: string; url: string }
  | { kind: "file"; url: string };

export interface Still {
  image: ImageBitmap;
  aspect: number;
  warned?: boolean;
}

export interface CinemaScreen {
  position: number[];
  rotation: number[];
}

export interface State {
  l: CinemaLoad;
  abort: AbortController;
  phase: "config" | "idle" | "playing";
  config?: Record<string, unknown>;
  configText?: string;
  configFrom?: string;
  source?: VideoSource | null;
  sync?: CinemaSync;
  scene?: string;
  placeScene?: string;
  movedEnvironment?: boolean;
  cc?: string;
  screen?: unknown;
  copied: number;
  still: Still | "loading" | "none" | null;
  stillAspect: number | null;
  stillCropping?: boolean;
  stillShown: boolean;
  wantFrames?: boolean;
  waiting?: boolean;
  dead?: boolean;
  retryTimer?: ReturnType<typeof setTimeout>;
  copyWarned?: boolean;
}

// A render's video (./exact-video.ts) and its own frame rules, on the render's clock.
export interface RenderState {
  sync: CinemaSync;
  video: ExactVideo | null;
  framed: boolean;
  // the last frame's video time
  target: number;
}

export interface Diagnostics {
  state: string;
  samples: number[][];
  record?: boolean;
  copies?: number;
  failures?: number;
  config?: unknown;
  from?: string;
  scene?: string;
  source?: string;
  frames?: number[][];
  src?: VideoSource;
  still?: boolean;
  last?: Record<string, unknown>;
}
