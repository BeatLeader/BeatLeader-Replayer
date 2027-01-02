// The page's state shared by its modules: the URL's switches, the settings, the diagnostics, the services, the loads.
import type { PageView } from "../../islands/page/page-view.svelte.ts";
import type { ReplayInfo as ChromeReplayInfo } from "../../islands/chrome/details/info-types.ts";
import type { MapLeaderboard } from "../../islands/chrome/map-view/leaderboard.svelte.ts";
import type { MapEdit } from "../../islands/chrome/map-view/map-edit.svelte.ts";
import type { MapTools } from "../../islands/chrome/map-view/map-tools.ts";
import type { ClipTool } from "../../islands/clip/clip.svelte.ts";
import type { InspectTool } from "../../islands/inspect/inspect.svelte.ts";
import type { Overlay } from "../../islands/chrome/overlay/overlay.svelte.ts";
import type { PreviewUi } from "../../islands/chrome/preview/preview.svelte.ts";
import type { Ui } from "../../islands/chrome/ui/ui.svelte.ts";
import type { LazyPlaylist } from "../../islands/playlist/lazy.ts";
import type { LazyStartPage } from "../../islands/start/lazy.ts";
import type { Cinema } from "../cinema/cinema.ts";
import type { RecordedModel } from "../custom-models/custom-models.svelte.ts";
import type { CustomLevels } from "../library/custom-levels.ts";
import type { ReeSabers } from "../reesabers/reesabers.svelte.ts";
import { gameView } from "../early.ts";
import type { EmbedControl, Source } from "../embed/embed.ts";
import type { LoadingBackground } from "../../islands/page/loading-background.svelte.ts";
import type {
  IntroSkip,
  MediaSession,
  Pauser,
  RandomReplay,
} from "../chrome/extras.ts";
import type { HitScoreConfigs } from "../hud/hit-score-configs.svelte.ts";
import type { HitScores } from "../hud/hit-scores.ts";
import type { HitSounds } from "../audio/hit-sounds.ts";
import type { Hud } from "../hud/hud.ts";
import type { Loader } from "../load/loader.ts";
import type { InflateStream } from "../load/pack.ts";
import type { LocalWatch } from "../library/local-watch.ts";
import type { LocalMap, MapsFolder } from "../library/maps-folder.svelte.ts";
import type { MapSettings } from "../settings/map-settings.ts";
import { WheelSteps } from "../map-view/map-view.ts";
import type { Player } from "../pkg/bsr_web.js";
import { integrationPage, viewOf, viewPage } from "../load/query.ts";
import { GAME_SETTINGS, Settings } from "../settings/settings.ts";
import type { Showcase } from "../embed/showcase.ts";
import type { Sequence } from "../compilation/sequence.ts";
import type { Song } from "../audio/song.ts";
import type { SongSpectrum } from "../map-view/spectrum.ts";
import type { ViewerSettings } from "../settings/viewer.ts";
import type { Vivify } from "../vivify/vivify.ts";

export const params = new URLSearchParams(location.search);
const number = (name: string): number | null =>
  params.get(name) !== null ? parseFloat(params.get(name)!) : null;
export const benchFps: number | null =
  params.get("bench") !== null ? number("bench") || 60 : null;
const timeMs = parseFloat((params.get("time") || "").trim());
export const timeParam: number | null = isNaN(timeMs) ? null : timeMs / 1000;
export const held: number | null =
  params.get("t") !== null
    ? number("t")
    : benchFps !== null
      ? timeParam || 0
      : null;
// a game capture's frames frozen before its first pose's shot: its settle (60) + one
export const CAPTURE_FROZEN_FRAMES = 61;
export const diag = !!params.get("diag");
export const vivifyOff = params.get("vivify") === "0";
export const gameSettings = gameView;

export const view = viewOf(params);

// `?random=0|1` decides whether a random replay follows the end of this one. Without it there is none inside another
// page's frame or for what integrations open (TARF, TA live, compilations, configurations): they choose what plays next.
function randomReplayPage(): Record<string, boolean> {
  const random = params.get("random");
  if (random === "1" || random === "0")
    return { autoplayRandomScore: random === "1" };
  const link = params.get("link") || params.get("replayUrl") || "";
  const integration =
    [
      "tarfPath",
      "tarfpath",
      "taLive",
      "liveSource",
      "livesource",
      "bkmc",
      "acFile",
      "config",
      "compositor",
      "multiview",
    ].some((name) => params.has(name)) ||
    /\.(tarf|bkmc|bkacr|bkaccmp|bkacf)(?:[?#]|$)/i.test(link);
  return window.parent !== window || integration
    ? { autoplayRandomScore: false }
    : {};
}

export const settings = new Settings({
  ...(gameSettings ? GAME_SETTINGS : {}),
  ...viewPage(view),
  ...integrationPage(params),
  ...randomReplayPage(),
});

export interface MapView {
  source: PreviewSource;
  hash: string | null;
  difficulty: string | null | undefined;
  mode: string | null | undefined;
}

export interface PreviewSource {
  key?: string;
  hash?: string;
  zip?: string;
  leaderboard?: string;
  file?: File;
  local?: LocalMap;
}

export interface CurrentSource {
  scoreId?: string;
  link?: string;
  playlistId?: string;
  playlistItemId?: number;
  playlistEntry?: string;
}

export interface Session {
  replayEnd?: number;
  songDuration?: number;
  characteristic?: string;
  difficulty?: string;
}

export interface ReplayInfo extends ChromeReplayInfo {
  mode?: string;
  difficulty?: string;
  // the environment the player played in: its scene, or its name in some of BeatLeader's replays
  environment?: string;
  failTime?: number;
  speed?: number;
}

export interface LoadInfo {
  preview?: boolean;
  song?: string;
  mapper?: string;
  hash?: string;
  player?: string;
  replay?: ReplayInfo;
  difficulty?: string;
  mode?: string;
}

export interface LiveOfLoad {
  kind?: "map" | "menu" | "ta";
  startAt?(): number;
  restage?(): void;
  due?(): boolean;
}

export interface PushedSong {
  want(t: number): void;
  playable: Promise<unknown>;
  push(bytes: Uint8Array): void;
  end(): void;
  restart(): void;
}

export interface Load {
  loader: Loader;
  session: Session | null;
  env: string | null;
  envDone: boolean;
  songReady: boolean;
  songSource: { kept?: true; url?: string; pushed?: true; bytes?: true } | null;
  vivifyDone: boolean;
  ready: boolean;
  started: boolean;
  finished: boolean;
  gesture: boolean;
  startTime: number;
  loadedFrames: number;
  message: string;
  drawn: boolean;
  shown: boolean;
  preview: boolean;
  keepSong: boolean;
  mapView: MapView | null;
  swap: boolean;
  resumeSong: boolean;
  scrubPaused?: boolean;
  first: boolean;
  stage: "pending" | "committed" | "promoted" | "cancelled" | null;
  deferred: (() => void)[] | null;
  stageFresh: boolean;
  keepCanvas: boolean;
  scoreId: string | null;
  previousView: MapView | null;
  maybeStart: () => void;
  sessionIn: (session: Session) => void;
  live?: LiveOfLoad;
  cinemaScene?: string | null;
  scene?: string;
  heldPcm?: boolean;
  heldSeconds?: number;
  heldSong?: boolean;
  coverChecked?: boolean;
  waitingGesture?: boolean;
  songStarts?: boolean;
  audioStarted?: boolean;
  info?: LoadInfo;
  replayInfo?: ReplayInfo;
  // the map's scene is in, the pack waits for the replay's head ("Player's environment")
  environmentWaits?: boolean;
  songLater?: (() => void) | null;
  pushed?: PushedSong;
  stagedSession?: Session;
  vivifyKept?: boolean;
  vivifyMap?: boolean;
  previewSource?: PreviewSource;
  reloadAt?: number;
  commitMs?: number;
  songLengthSent?: boolean;
  firstFrames?: { at: number; cpu: number; dt: number; t: number }[];
  hitsAt?: number;
  framesDoneForHits?: boolean;
}

export interface PageLiveView {
  status?: string | null;
  error?: string | null;
  playerId: string;
  userPaused: boolean;
  following: boolean;
  holding: boolean;
  start(playerId: string): void;
  stop(): void;
  goLive(): void;
  shows(playerId: string): boolean;
  clampSeek(t: number): number;
  seeked(t: number): void;
  togglePlay(): boolean;
  frame(t: number, now: number): void;
  holdText(): string | null;
  loadingText(l: Load): string;
}

export interface Frame {
  dt: number;
  cpu: number;
  t: number;
  ui: number;
  // the animation frames skipped before it, the GPU being behind
  held: number;
}

export interface Diagnostics {
  frames: Frame[];
  timing: Record<string, number>;
  pageTiming?: Record<string, number>;
  events: object[];
  error?: string;
  timeBase?: number;
  [name: string]: unknown;
}

export const bsr: Diagnostics = ((
  window as unknown as { __bsr: Diagnostics }
).__bsr = { frames: [], timing: {}, events: [] });

// The replay's own saber, such as a TournamentAssistant player's shared one; null when it names none.
export function recordedSaber(saber: RecordedModel | null | undefined) {
  const models = bsr.customModels as
    { recordedSaber(saber: RecordedModel | null): void } | undefined;
  models?.recordedSaber(saber || null);
}

class PageState {
  timeBase = 0;
  player!: Player;
  song!: Song;
  ui!: Ui;
  view!: PageView;
  huds!: Hud;
  cameras!: NonNullable<ViewerSettings["camera"]>;
  info!: Ui["info"];
  introSkip!: IntroSkip;
  pauser!: Pauser;
  random!: RandomReplay;
  media!: MediaSession;
  gameView!: NonNullable<ViewerSettings["jump"]>;
  colors!: ViewerSettings["colors"];
  hitScores!: HitScores;
  hitScoresUi!: HitScoreConfigs;
  reesabers!: ReeSabers;
  switches!: ViewerSettings;
  mapSettings!: MapSettings;
  hitSounds!: HitSounds;
  playlist!: LazyPlaylist;
  customLevels!: CustomLevels;
  mapsFolder!: MapsFolder;
  overlay!: Overlay;
  cinema!: Cinema;
  startPage!: LazyStartPage;
  previewUi!: PreviewUi;
  loadBg!: LoadingBackground;
  mapTools!: MapTools;
  clip!: ClipTool;
  inspect!: InspectTool;
  songSpectrum!: SongSpectrum;
  mapLeaderboard!: MapLeaderboard;
  mapEdit!: MapEdit;
  showcase!: Showcase;
  compilation!: Sequence;
  // a compilation downloading and its recordings being read, before its first clip loads
  compilationLoading = false;
  embedControl: EmbedControl | null = null;
  vivify: Vivify | null = null;
  previewPassThrough = false;
  previewZen = view.zen;
  bpmOrigins = [0];
  #wheelSteps: WheelSteps | null = null;
  get wheelSteps(): WheelSteps {
    return (this.#wheelSteps ??= new WheelSteps());
  }
  currentSource: CurrentSource | null = null;
  hadGesture = false;
  unlocked = false;
  historyIndex: number = (history.state && history.state.replayIndex) || 0;
  historyLength = this.historyIndex + 1;
  loads = 0;
  objectsLoaded = false;
  loadedEnv: string | null = null;
  envLoading: {
    env: string;
    promise: Promise<void>;
    stream: InflateStream | null;
  } | null = null;
  load: Load | null = null;
  pending: Load | null = null;
  liveView: PageLiveView | null = null;
  liveStarts = 0;
  localWatch: LocalWatch | null = null;
  speedFromUrl = false;
  embeddedSource: Source | null = null;
  // the map editor's edit mode (edit-mode.ts): the editor drives the scene, no "PAUSED" title
  editing = false;
  embeddedTransport: {
    playing?: boolean;
    time?: number;
    rate?: number;
    volume?: number;
    hitsoundVolume?: number;
  } = {};
  embeddedCamera: {
    mode: "free" | "pov" | "raw";
    px?: number;
    py?: number;
    pz?: number;
    rx?: number;
    ry?: number;
  } | null = null;
  embeddedPreview: {
    replay: string | null;
    replayAvailable: boolean | null;
  } | null = null;
  previewLookups = 0;
  // a video render drives the frames meanwhile
  rendering = false;
}

export const page = new PageState();
bsr.settings = settings;
bsr.view = view;

export function mark(name: string, at = performance.now()) {
  if (bsr.timing[name] === undefined)
    bsr.timing[name] = Math.round(at - page.timeBase);
}

export function duration(): number {
  const { song, load } = page;
  if (song && song.duration > 0) return song.duration;
  const session = load && load.session;
  return Math.max(
    (session && session.replayEnd) || 0,
    (session && session.songDuration) || 0,
  );
}

export function currentTime(): number {
  const load = page.load;
  if (held !== null) return held;
  if (!load || !load.started) return load ? load.startTime : 0;
  // the scene shows the song as heard, soundDelay ahead of it, paused too
  const time = Math.max(
    0,
    page.song.currentTime() +
      (settings.num("soundDelay") || 0) -
      page.song.outputDelay(),
  );
  // The pauser stops a finished replay up to a second late in a hidden tab (Chrome throttles its timers).
  return load.finished ? Math.min(time, duration()) : time;
}
