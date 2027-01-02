// Loads a replay and its map into the player as the bytes arrive, then sets the session up a time slice per task.

import * as mapFiles from "./map-files.ts";
import * as previewLoad from "./preview-load.ts";
import * as replayStream from "./replay-stream.ts";
import * as tarfLoad from "./tarf-load.ts";
import * as boot from "../boot-pkg.ts";
import { getApiUrl, net, normalizeLink, replaceCdnUrl } from "../net/net.ts";
import type { CustomLevels, MapFiles } from "../library/custom-levels.ts";
import {
  LoadText,
  beatsaver_key_url,
  load_text,
  player_score_error,
  player_score_url,
  read_player_score,
  read_player_score_map,
  ready_at,
  type Player,
} from "../pkg/bsr_web.js";
import { pickDifficulty, type DifficultySet } from "./query.ts";
import type { Tarf } from "../live/tarf-shell.ts";
import type {
  LoaderResources,
  LoaderHooks,
  PreviewState,
  ScoreJson,
  LocalWatchTarget,
  LoaderSession,
  LoaderOptions,
  HeldMap,
  Failed,
  PreviewRequest,
  ReplayHeadInfo,
  LiveSummary,
  MenuFiles,
  MapInfo,
} from "./loader-types.ts";
import { fetchScore } from "./prefetch.ts";
import { noProgress, type Progress } from "./progress.ts";
import { readScore, reportWatch, okText, normalizeHash } from "./requests.ts";
import { yieldTask } from "./yield-task.ts";

export const READY_AHEAD = boot.ready_ahead();

// with the page's own frame work under a 60 Hz frame
const SETUP_SLICE_MS =
  parseFloat(new URLSearchParams(location.search).get("setupSlice") ?? "") ||
  10;

export class Loader {
  player: Player;
  resources: LoaderResources | null;
  hooks: LoaderHooks;
  startTime: number;
  whole: boolean;
  song: boolean;
  keepSong: boolean;
  mirror: boolean;
  customLevels: CustomLevels | null;
  controller = new AbortController();
  signal = this.controller.signal;
  replayReady = false;
  mapReady = false;
  started = false;
  mapRequested = false;
  environment: string | null = null;
  preview: PreviewState | null = null;
  keepMap: Loader | null;
  holdMap: boolean;
  held: HeldMap | null = null;
  mapHash: string | null = null;
  meta: { song?: string; mapper?: string } = {};
  swapped = false;
  mapComplete: Promise<void>;
  resolveMapComplete!: () => void;
  mode?: string;
  difficulty?: string;
  score?: ScoreJson;
  tarf?: Tarf;
  // what opens the replay again (the Rendering tab's queue): the page query's switches naming it, else its files
  opened?: Record<string, string>;
  files?: File[];
  live?: { recordingId?: unknown; menu?: boolean; ended?: boolean };
  localWatch?: LocalWatchTarget;
  localMap?: boolean;
  localFiles?: MapFiles;
  folderUrl?: string | null;
  coverZips?: string[];
  zipUrl?: string;
  songStreamed?: boolean;
  frames?: { received: number; total: number; since: number };
  replayProgress: Progress = noProgress();
  mapProgress: Progress = noProgress();
  setupSlices?: [number, number][];
  session?: LoaderSession;

  constructor(
    player: Player,
    hooks: LoaderHooks,
    {
      startTime = 0,
      whole = false,
      mirror = true,
      customLevels = null,
      song = true,
      keepSong = false,
      keepMap = null,
      resources = null,
      holdMap = false,
    }: LoaderOptions = {},
  ) {
    this.player = player;
    this.resources = resources;
    this.hooks = hooks;
    this.startTime = startTime;
    this.whole = whole;
    this.song = song;
    this.keepSong = keepSong;
    this.mirror = mirror;
    this.customLevels = customLevels;
    this.keepMap = keepMap;
    this.holdMap = holdMap;
    this.mapComplete = new Promise(
      (resolve) => (this.resolveMapComplete = resolve),
    );
  }

  abort() {
    this.controller.abort();
  }

  mark(name: string) {
    this.hooks.timing(name);
  }

  fail(message: string) {
    if (!this.signal.aborted) this.hooks.failed(message);
  }

  keepOrReset(mode: string, difficulty: string): boolean {
    const kept =
      !!this.keepMap &&
      this.keepMap.mapHash === this.mapHash &&
      this.player.swap_replay(mode, difficulty);
    if (this.keepMap && !kept) this.unswap();
    if (!kept) this.player.reset(mode, difficulty);
    return kept;
  }

  async loadScore(
    scoreId: string,
    { countWatch = true }: { countWatch?: boolean } = {},
  ): Promise<void> {
    this.hooks.status(`score ${scoreId}`);
    this.opened = { scoreId };
    const data = await fetchScore(scoreId, this.signal);
    if (this.signal.aborted) return;
    this.mark("score");
    const score = readScore(data);
    if ("failure" in score) {
      this.fail(score.failure);
      return;
    }
    this.score = data!;
    const { mode, difficulty } = score;
    this.mapHash = score.mapHash;
    this.meta = { song: data!.song.name, mapper: data!.song.mapper };
    const kept = this.keepOrReset(mode, difficulty);
    this.hooks.info({
      player: data!.player && data!.player.name,
      song: data!.song && data!.song.name,
      mapper: data!.song && data!.song.mapper,
      difficulty,
      mode,
    });
    if (this.hooks.score) this.hooks.score(data);
    if (kept) this.adoptMap(this.keepMap!);
    else
      mapFiles.loadMap(this, {
        hash: score.hash,
        mapFolderUrl: score.mapFolderUrl,
        mode,
        difficulty,
      });
    replayStream.streamReplay(this, score.replay, score.layout);
    if (countWatch) reportWatch(data!.id);
  }

  async loadPlayerScore(
    {
      id,
      hash,
      playerID,
      difficulty,
      mode,
      context,
    }: {
      id: string | null;
      hash: string | null;
      playerID: string;
      difficulty: string;
      mode: string;
      context: string;
    },
    options: { countWatch?: boolean } = {},
  ): Promise<void> {
    this.hooks.status("score");
    try {
      if (!hash) {
        const response = await fetch(net(beatsaver_key_url(String(id))), {
          signal: this.signal,
        });
        const map: { hash: string } | Failed = JSON.parse(
          read_player_score_map(
            String(id),
            JSON.stringify(response.ok ? await response.json() : null),
          ),
        );
        if ("failure" in map) return this.fail(map.failure);
        hash = map.hash;
      }
      const scoreResponse = await fetch(
        net(
          player_score_url(
            getApiUrl(),
            context,
            playerID,
            hash,
            difficulty,
            mode,
          ),
        ),
        { signal: this.signal },
      );
      const answer = await okText(scoreResponse);
      if (this.signal.aborted) return;
      const score: { id: string } | Failed = JSON.parse(
        read_player_score(answer, playerID, difficulty, mode),
      );
      if ("failure" in score) return this.fail(score.failure);
      return this.loadScore(score.id, options);
    } catch (error) {
      if (!this.signal.aborted)
        this.fail(
          player_score_error(String((error as Error).message || error)),
        );
    }
  }

  loadPreview(
    source: PreviewRequest,
    options: previewLoad.PreviewOptions = {},
  ): Promise<void> {
    return previewLoad.loadPreview(this, source, options);
  }

  choose(sets: DifficultySet[]) {
    const preview = this.preview!;
    const pick = pickDifficulty(sets, preview.mode, preview.difficulty);
    if (!pick) throw new Error(load_text(LoadText.NoPlayableDifficulty));
    preview.chosen = pick;
    preview.sets = sets;
    this.mode = pick.characteristic;
    this.difficulty = pick.difficulty;
    this.player.set_played(this.mode, this.difficulty);
    if (this.hooks.difficulties) this.hooks.difficulties(sets, pick);
  }

  chooseFromInfo() {
    if (!this.preview || this.preview.chosen) return;
    const sets: DifficultySet[] | null = JSON.parse(
      this.player.map_difficulties(),
    );
    if (!sets) return;
    this.choose(sets);
  }

  loadLink(link: string): Promise<void> | void {
    this.opened = { link };
    if (/\.tarf(?:[?#]|$)/i.test(link)) return tarfLoad.loadTarfUrl(this, link);
    this.player.reset("", "");
    replayStream.streamReplay(
      this,
      normalizeLink(replaceCdnUrl(link)),
      null,
      (info) =>
        mapFiles.loadMap(this, {
          hash: info.hash,
          mode: info.mode,
          difficulty: info.difficulty,
        }),
    );
  }

  loadUrls(mapUrl: string, bsorUrl: string) {
    this.opened = { map: mapUrl, bsor: bsorUrl };
    this.player.reset("", "");
    replayStream.streamReplay(this, bsorUrl, null);
    this.mapRequested = true;
    mapFiles.fetchZip(this, mapUrl, []).catch((e) => this.fail(String(e)));
  }

  async loadFiles(bsorFile: File, zipFile?: File | null): Promise<void> {
    this.files = zipFile ? [bsorFile, zipFile] : [bsorFile];
    const bytes = new Uint8Array(await bsorFile.arrayBuffer());
    if (
      bytes[0] === 84 &&
      bytes[1] === 65 &&
      bytes[2] === 82 &&
      bytes[3] === 70
    )
      return tarfLoad.loadTarf(this, bytes, zipFile);
    this.player.reset("", "");
    const info: ReplayHeadInfo = JSON.parse(this.player.replay_whole(bytes));
    this.mark("replayHead");
    this.hooks.info({
      player: info.playerName,
      song: info.songName,
      mapper: info.mapper,
      difficulty: info.difficulty,
      mode: info.mode,
      replay: info,
    });
    this.replayDone();
    if (zipFile) {
      this.mapRequested = true;
      await mapFiles.pushZipStream(this, zipFile.stream(), zipFile.size);
    } else {
      mapFiles.loadMap(this, {
        hash: info.hash,
        mode: info.mode,
        difficulty: info.difficulty,
      });
    }
  }

  loadTarfUrl(url: string, mapUrl: string | null = null): Promise<void> {
    this.opened = mapUrl ? { tarfPath: url, map: mapUrl } : { tarfPath: url };
    return tarfLoad.loadTarfUrl(this, url, mapUrl);
  }

  // A compilation's clip, read when the compilation was opened.
  async loadTarfClip(tarf: Tarf): Promise<void> {
    try {
      this.hooks.status("Clip");
      await tarfLoad.loadTarf(this, null, null, null, tarf);
    } catch (e) {
      this.fail(`Clip: ${(e as Error).message || e}`);
    }
  }

  loadLive(
    summary: LiveSummary | null | undefined,
    map: { song?: { mapFolderUrl?: string | null } | null } | null = null,
    folder: string | undefined = undefined,
  ) {
    const i = (summary && summary.info) || {};
    const mode = i.mode || "Standard";
    const difficulty = i.difficulty || "ExpertPlus";
    this.mapHash = normalizeHash(i.hash || "");
    this.meta = { song: i.songName, mapper: i.mapper };
    this.live = { recordingId: summary ? summary.id : null };
    const kept = this.keepOrReset(mode, difficulty);
    this.hooks.status("live");
    // the info card reads the player info JSON's names (playerId)
    this.hooks.info({
      player: i.playerName,
      song: i.songName,
      mapper: i.mapper,
      difficulty,
      mode,
      replay: { ...i, playerId: i.playerID },
      live: true,
    });
    if (kept) this.adoptMap(this.keepMap!);
    else
      mapFiles.loadMap(this, {
        hash: i.hash || "",
        mapFolderUrl:
          map && map.song && map.song.mapFolderUrl
            ? map.song.mapFolderUrl
            : folder || undefined,
        mode,
        difficulty,
      });
  }

  loadMenu(files: MenuFiles) {
    this.player.reset("Standard", "ExpertPlus");
    this.mapHash = "menu";
    this.meta = { song: "Menu" };
    this.live = { menu: true };
    this.hooks.status("live");
    this.mapRequested = true;
    const info: MapInfo = JSON.parse(this.player.map_info(files.info));
    this.player.map_file(files.difficultyName, files.difficulty);
    this.player.map_files_done();
    this.player.live_info(files.infoBytes);
    this.setEnvironment(info.environment);
    this.mapDone();
    this.resolveMapComplete();
  }

  liveInfo() {
    this.mark("replayHead");
  }

  liveReady() {
    if (this.replayReady) return;
    this.mark("replayReady");
    this.replayDone();
  }

  liveEnd() {
    this.player.replay_frames_done();
    this.mark("framesDone");
    if (this.live) this.live.ended = true;
    this.liveReady();
  }

  replayDone() {
    this.replayReady = true;
    this.tryStart();
  }

  readyAt(): number {
    return ready_at(
      this.startTime,
      this.hooks.now ? this.hooks.now() : undefined,
    );
  }

  environmentFromZip(): boolean {
    if (this.environment !== null) return true;
    const env = this.player.environment();
    if (env === undefined) return false;
    this.setEnvironment(env);
    return true;
  }

  setEnvironment(scene: string | null | undefined) {
    if (this.environment !== null) return;
    this.environment = scene || "";
    this.hooks.environment(this.environment);
  }

  mapDone() {
    this.mapReady = true;
    // The status named the map's download ("map folder", "map zip"), which is over: left up while the environment or
    // the song still loads, it reads as a stall
    this.hooks.status("");
    this.tryStart();
  }

  adoptMap(prev: Loader) {
    this.swapped = true;
    this.mapRequested = true;
    this.mode = this.mode || prev.mode;
    this.difficulty = this.difficulty || prev.difficulty;
    this.mapHash = this.mapHash || prev.mapHash;
    this.meta = Object.keys(this.meta).length ? this.meta : prev.meta;
    this.folderUrl = prev.folderUrl;
    this.coverZips = prev.coverZips;
    this.zipUrl = prev.zipUrl;
    this.localMap = prev.localMap;
    this.localFiles = prev.localFiles;
    this.localWatch = prev.localWatch;
    this.held = prev.held;
    this.songStreamed = prev.songStreamed;
    this.resolveMapComplete();
    this.mapDone();
  }

  unswap() {
    this.keepMap = null;
    if (this.hooks.unswap) this.hooks.unswap();
  }

  tryStart() {
    if (
      this.started ||
      !this.replayReady ||
      !this.mapReady ||
      this.signal.aborted
    )
      return;
    const setupAt = performance.now();
    try {
      const preview = this.preview;
      const zenWalls = () =>
        (this.hooks.zenWalls && this.hooks.zenWalls()) || 0;
      if (
        !(preview
          ? preview.zen
            ? this.player.start_preview_zen(zenWalls())
            : this.player.start_preview(preview.passThrough)
          : this.player.start())
      )
        return;
    } catch (error) {
      this.fail(String(error));
      return;
    }
    this.started = true;
    this.runSetup(setupAt).catch(
      (e) => !this.signal.aborted && this.fail(String(e)),
    );
  }

  async runSetup(setupAt: number) {
    let result: string | undefined;
    this.setupSlices = [];
    for (;;) {
      const time = performance.now();
      result = this.player.setup_step(SETUP_SLICE_MS);
      this.setupSlices.push([
        Math.round(time - setupAt),
        +(performance.now() - time).toFixed(1),
      ]);
      if (result) break;
      await yieldTask();
      if (this.signal.aborted) return;
    }
    this.hooks.timing("setup", setupAt);
    this.mark("session");
    const session: LoaderSession = (this.session = JSON.parse(result));
    this.setEnvironment(session.environment);
    this.hooks.ready(session);
  }
}
