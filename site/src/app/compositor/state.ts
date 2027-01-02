// The compositor page's state shared by its modules: one canvas / device, one music clock, the players by id.
import type { CompositorView } from "../../islands/compositor/compositor-view.svelte.ts";
import type { HitSounds } from "../audio/hit-sounds.ts";
import type { Song } from "../audio/song.ts";
import type { EmbedControl } from "../embed/embed.ts";
import type { Compositor as GpuCompositor } from "../pkg/bsr_web.js";
import type { Settings } from "../settings/settings.ts";
import type { CompositorAssets } from "./assets.ts";
import type { Entry } from "./entry.ts";
import type { CompositorConfig, ViewSpec } from "./protocol.ts";

export interface Diagnostics {
  compositor: true;
  frames: unknown[];
  errors: string[];
  prepared: number;
  rendered: number;
  frameCount?: number;
  cpuMs?: number;
  state?: object;
  gpu?: GpuCompositor;
  song?: Song;
  players?: Map<string, Entry>;
}

export interface ConfigState extends Required<
  Omit<CompositorConfig, "transport" | "audio" | "views">
> {
  views: ViewSpec[] | null;
  audio?: string | null;
}

class CompositorState {
  page!: CompositorView;
  canvas!: HTMLCanvasElement;
  cssWidth = Math.max(1, window.innerWidth);
  cssHeight = Math.max(1, window.innerHeight);
  maxCanvas = 8192;
  canvasBudget = Infinity;
  diagnostics!: Diagnostics;
  context!: AudioContext;
  song!: Song;
  assets!: CompositorAssets;
  audioSettings!: Settings;
  hitSounds!: HitSounds;
  readonly players = new Map<string, Entry>();
  readonly targets = new Map<string, number>();
  readonly config: ConfigState = {
    players: [],
    views: null,
    layout: "auto",
    focus: null,
    showNames: true,
    settings: {},
    scores: { rateHz: 10 },
    enabled: true,
    liveStart: { waitForAll: false, waitSeconds: 30 },
  };
  gpu: GpuCompositor | undefined;
  control!: EmbedControl;
  // the player whose song plays
  owner: Entry | null = null;
  audioKey: string | null = null;
  audioSerial = 0;
  started = false;
  loadingAudio = false;
  wantedPlaying = true;
  held = false;
  // a live map's song waits for the other players to load it
  gathering = false;
  liveAnchored = false;
  following = true;
  disposed = false;
  lastFrame = 0;
  lastState = 0;
  lastScore = 0;
  nextTarget = 1;
  rateOverride: number | null = null;
  preroll: { time: number; at: number } | null = null;
  pendingTime = 0;
  baseRate = 1;
  volume = 0.5;
  hitVolume = 0.5;
}

export const compositor = new CompositorState();
