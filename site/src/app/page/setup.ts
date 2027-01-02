// The page's services over the player: the chrome, the panels, the song and the page's modules.
import ICON_PATHS from "../../../../shared/icons.json" with { type: "json" };
import { Bookmarks } from "../../islands/chrome/map-view/bookmarks.svelte.ts";
import { EffectsToggle } from "../../islands/chrome/map-view/effects-toggle.svelte.ts";
import { MapTools } from "../../islands/chrome/map-view/map-tools.ts";
import { SeekSteps } from "../../islands/chrome/map-view/seek-steps.svelte.ts";
import { MapLeaderboard } from "../../islands/chrome/map-view/leaderboard.svelte.ts";
import { MapEdit } from "../../islands/chrome/map-view/map-edit.svelte.ts";
import { Overlay } from "../../islands/chrome/overlay/overlay.svelte.ts";
import { PreviewUi } from "../../islands/chrome/preview/preview.svelte.ts";
import { Ui } from "../../islands/chrome/ui/ui.svelte.ts";
import { ClipTool } from "../../islands/clip/clip.svelte.ts";
import { InspectTool } from "../../islands/inspect/inspect.svelte.ts";
import { mountHitScores } from "../../islands/hitscores/mount.ts";
import { LoadingBackground } from "../../islands/page/loading-background.svelte.ts";
import { LazyPlaylist } from "../../islands/playlist/lazy.ts";
import { mountReeSabers } from "../../islands/reesabers/mount.ts";
import { LazyStartPage } from "../../islands/start/lazy.ts";
import { Cinema } from "../cinema/cinema.ts";
import {
  type CustomModels,
  customModels,
} from "../custom-models/custom-models.svelte.ts";
import { CustomLevels, type DirEntry } from "../library/custom-levels.ts";
import {
  audioContext,
  earlyPack,
  envOverride,
  objects as objectsFile,
  packOf,
  playerScene,
  sceneOfPack,
} from "../early.ts";
import { randomShot, showShot } from "../start/env-shots.ts";
import { MediaSession, Pauser } from "../chrome/extras.ts";
import { HitScoreConfigs } from "../hud/hit-score-configs.svelte.ts";
import { HitScores } from "../hud/hit-scores.ts";
import { HitSounds } from "../audio/hit-sounds.ts";
import { Hud } from "../hud/hud.ts";
import { READY_AHEAD } from "../load/loader.ts";
import { prefetchScore } from "../load/prefetch.ts";
import { MapSettings } from "../settings/map-settings.ts";
import { MapsFolder } from "../library/maps-folder.svelte.ts";
import { fetchWithLogin, getApiUrl, net } from "../net/net.ts";
import type { Player } from "../pkg/bsr_web.js";
import { difficultyName } from "../chrome/difficulties.ts";
import { trendingRules } from "../start/start-lists.ts";
import {
  parseMapQuery,
  parsePlaylistId,
  parseReplayQuery,
  youtubeVideoId,
} from "../load/query.ts";
import { VideoSong } from "../../editor/song/video.svelte.ts";
import { ReeSabers } from "../reesabers/reesabers.svelte.ts";
import { Song } from "../audio/song.ts";
import { renderable, replayEnd, viewAspect } from "../render/frames.ts";
import { fileName, titleOf } from "../render/names.ts";
import { RenderQueue } from "../render/queue.ts";
import { SongSpectrum } from "../map-view/spectrum.ts";
import { ViewerSettings } from "../settings/viewer.ts";
import {
  mountCinemaLayer,
  mountClipLayer,
  mountInspectLayer,
  mountMapSettingsBanner,
  mountSideViews,
  reactive,
} from "./views.svelte.ts";
import { loadEnvironment, mapScene } from "./environment.ts";
import {
  editFiles,
  editLocal,
  editNewMap,
  editMap,
  editShown,
  mapEditHref,
  prefetchEditor,
} from "./edit-mode.ts";
import { listenToInput } from "./input.ts";
import { inspectActions } from "./inspection.ts";
import { holdForScrub, restart, seek, togglePlay } from "./loads.ts";
import {
  backToMapPreview,
  inMapView,
  mapViewOf,
  mapViewScore,
  mapViewStep,
  mapViewWheel,
  mapScoreUrl,
  openFromLeaderboard,
  previewTarget,
  showLocalMaps,
  startLocalWatch,
} from "./map-view.ts";
import {
  appLinksOffered,
  copyUrl,
  goHome,
  openFiles,
  openFromHost,
  closeFromHost,
  openInApp,
  openPlaylist,
  openPreview,
  openQuery,
  openReplay,
  openScore,
  previewDifficulty,
} from "./navigation.ts";
import {
  previewNotesChoice,
  setPreviewNotes,
  setPreviewPassThrough,
  updateHiddenPill,
  zenReload,
  zenWallsCode,
} from "./preview.ts";
import {
  bsr,
  currentTime,
  duration,
  gameSettings,
  held,
  mark,
  page,
  params,
  settings,
  view,
} from "./state.ts";

export function setUp(player: Player) {
  const uploads = () =>
    (bsr.customModels as CustomModels | undefined)?.uploads() ?? [];
  const reesabersUi = new ReeSabers(player, settings, {
    gameView: gameSettings,
    params,
    onApplied: (r) => (bsr.reesabers = r),
    uploads,
    autoSubTab: (tab, sub) => page.ui.settingsPanel.autoSubTab(tab, sub),
  });
  mountReeSabers(reesabersUi, ICON_PATHS);
  page.reesabers = reesabersUi;
  bsr.reesabersUi = reesabersUi;
  bsr.customModels = customModels(player, settings, {
    onActiveChange: () => reesabersUi.changed(),
  });
  earlyPack.then((env) => {
    if (!page.loadedEnv && !page.envLoading)
      loadEnvironment(env).catch((e) => console.warn("environment", e));
  });
  objectsFile.then((bytes) => {
    if (bytes) {
      try {
        bsr.objectStats = player.load_objects(bytes);
      } catch (e) {
        console.warn("objects", e);
      }
    }
    page.objectsLoaded = true;
    mark("objects");
    if (page.load) page.load.maybeStart();
  });
  const song = new Song(audioContext);
  page.song = song;
  bsr.song = song;
  const songSpectrum = new SongSpectrum(
    (spectrum: HTMLCanvasElement) =>
      inMapView() && page.ui.timeline.setSpectrum(spectrum),
    (s: unknown) => (bsr.spectrumStats = s),
  );
  page.songSpectrum = songSpectrum;
  song.onSpectrum = {
    append: (
      pcm: Float32Array,
      rate: number,
      from: number,
      complete: boolean,
    ) => {
      if (pcm.length) player.append_song_pcm(pcm, rate, from);
      if (inMapView()) songSpectrum.append(pcm, rate, from, complete);
    },
    // channel 1 only when the difficulty requires AudioLink (its analysis reads both channels)
    set: (
      pcm: Float32Array,
      rate: number,
      complete: boolean,
      right: Float32Array | undefined,
    ) => {
      player.set_song_pcm(
        pcm,
        rate,
        complete,
        right && player.audio_link_wanted() ? right : undefined,
      );
      if (inMapView()) songSpectrum.song(pcm, rate);
    },
  };
  const loaded = () => !!(page.load && page.load.session);
  const playing = () =>
    !!(page.load && page.load.started && song.playing && held === null);
  const ui = new Ui(
    player,
    settings,
    {
      loaded,
      playing,
      finished: () => !!(page.load && page.load.finished),
      togglePlay,
      restart,
      seek,
      holdForScrub,
      currentTime,
      duration,
      setSpeed: (rate) => song.setSpeed(rate),
      setVolume: (v) => song.setVolume(v),
      openFiles,
      copyUrl,
      openInApp,
      previous: () => page.playlist.previous(),
      next: () => page.playlist.next(),
      openScore,
      randomLoaded: () =>
        loaded() &&
        !page.load!.preview &&
        !page.load!.mapView &&
        !page.load!.live,
      playlistActive: () => page.playlist.active || page.overlay.enabled,
      backToPreview: backToMapPreview,
      home: goHome,
    },
    ICON_PATHS,
  );
  page.ui = ui;
  bsr.ui = ui;
  const switches = new ViewerSettings(player, settings, {
    gameView: gameSettings,
    notify: ui.notify,
    hooks: {
      chromaMap: (on) => ui.setChromaMap(on),
      objects: () => updateHiddenPill(),
      mapScene,
    },
    panel: ui.settingsPanel,
    reactive,
  });
  page.switches = switches;
  mountSideViews(document.getElementById("stage")!, switches);
  page.cameras = switches.camera!;
  ui.camera = switches.camera;
  bsr.cameras = switches.camera;
  const pitch = () =>
    song.setPitchCompensation(
      settings.get("pitchCompensation"),
      settings.num("pitchCompensationTreshold"),
    );
  pitch();
  settings.onChange(
    (s, key) => (key === null || /^pitchCompensation/.test(key)) && pitch(),
  );
  settings.onChange((values, key) => {
    const load = page.load;
    if (
      (key !== null && key !== "environment") ||
      !load ||
      load.scene === undefined
    )
      return;
    const env =
      envOverride(settings) ||
      packOf(playerScene(settings, load.replayInfo?.environment) || load.scene);
    if (
      env === page.loadedEnv ||
      (page.envLoading && page.envLoading.env === env)
    )
      return;
    load.env = env;
    loadEnvironment(env).catch((e) => console.warn("environment", e));
  });
  page.gameView = switches.jump!;
  bsr.gameView = switches.jump;
  page.colors = switches.colors;
  bsr.colors = switches.colors;
  updateHiddenPill();
  bsr.switches = switches;
  if (page.loadedEnv) switches.environment(page.loadedEnv, mapScene());
  const mapSettings = new MapSettings(player, settings, {
    gameView: gameSettings,
    panel: ui.settingsPanel,
    markVolume: (marks) => (ui.volume.marks = marks),
    reactive,
  });
  page.mapSettings = mapSettings;
  mountMapSettingsBanner(mapSettings);
  bsr.mapSettings = mapSettings;
  // the music's own song time, without the scene's sound delay
  const hitSounds = new HitSounds(player, settings, song.context, {
    time: () => song.currentTime(),
    speed: () => song.speed,
    playing,
    contextTimeAt: (t: number) => song.contextTimeAt(t),
    voice: () => song.source,
  });
  page.hitSounds = hitSounds;
  bsr.hitSounds = hitSounds;
  const customLevels = new CustomLevels(settings, { reactive });
  page.customLevels = customLevels;
  ui.settingsPanel.views.customLevels = customLevels;
  bsr.customLevels = customLevels;
  const cinema = new Cinema(player, settings, {
    reactive,
    hooks: {
      environment: (scene) => {
        const load = page.load;
        if (
          !load ||
          load.scene === undefined ||
          envOverride(settings) ||
          playerScene(settings, load.replayInfo?.environment)
        )
          return false;
        load.cinemaScene = scene;
        const env = packOf(scene || load.scene);
        if (
          env !== page.loadedEnv &&
          !(page.envLoading && page.envLoading.env === env)
        ) {
          load.env = env;
          loadEnvironment(env).catch((e) => console.warn("environment", e));
        }
        return true;
      },
      loadedScene: () => {
        const load = page.load;
        const scene = load && (load.cinemaScene || load.scene);
        if (
          scene &&
          packOf(scene) ===
            (page.envLoading ? page.envLoading.env : page.loadedEnv)
        )
          return scene;
        return page.loadedEnv ? sceneOfPack(page.loadedEnv) : null;
      },
      cinemaMap: (on) => ui.setCinemaMap(on),
      status: (text) => ui.settingsPanel.setHint("cinemaStatus", { text }),
    },
  });
  page.cinema = cinema;
  ui.settingsPanel.views.cinema = cinema;
  mountCinemaLayer(document.getElementById("stage")!, cinema);
  const playlist = new LazyPlaylist(
    settings,
    {
      openReplay,
      openPlaylist,
      source: () => page.currentSource,
      finished: () => !!(page.load && page.load.finished),
      notify: ui.notify,
      prefetch: (id) => {
        const source = page.currentSource;
        if (source && String(source.scoreId) === String(id)) return;
        prefetchScore(id, {
          whole:
            params.get("whole") === "1" || !!settings.get("downloadFilesFirst"),
          song: held === null,
        });
      },
    },
    { icons: ICON_PATHS, fetchWithLogin, apiUrl: getApiUrl },
    {
      panel: document.getElementById("playlistPanel")!,
      picker: document.getElementById("playlistPicker")!,
      bar: {
        previous: document.getElementById("barPrevious") as HTMLButtonElement,
        next: document.getElementById("barNext") as HTMLButtonElement,
      },
    },
  );
  page.playlist = playlist;
  bsr.playlist = playlist;
  ui.playlistMenu = {
    available: () => playlist.canAddReplay(),
    open: () => playlist.openPicker(),
  };
  ui.settingsPanel.views.playlists = {
    open: (text) => {
      const id = parsePlaylistId(text);
      if (!id) return "Not a playlist id or link.";
      openPlaylist(id);
      return null;
    },
    openFile: (file) => playlist.openFile(file),
  };
  const huds = new Hud(player, settings);
  huds.restart = restart;
  page.huds = huds;
  bsr.hud = huds;
  const info = ui.info;
  page.info = info;
  const hitScores = new HitScores(player, settings, {
    gameView: gameSettings,
    context: () => info.data && info.data.validContexts,
  });
  page.hitScores = hitScores;
  bsr.hitScores = hitScores;
  const hitScoresUi = new HitScoreConfigs(hitScores, settings, {
    gameView: gameSettings,
  });
  page.hitScoresUi = hitScoresUi;
  mountHitScores(hitScoresUi, ICON_PATHS);
  bsr.hitScoresUi = hitScoresUi;
  const overlay = new Overlay(ui, {
    open: openFromHost,
    close: closeFromHost,
    source: () => page.currentSource,
    summary: () => info.summary(),
    barHeight: () => ui.els.controls.offsetHeight || 70,
  });
  page.overlay = overlay;
  bsr.overlay = overlay;
  info.navigate = (url) => overlay.navigate(url);
  if (!appLinksOffered()) {
    ui.setAppLinks(false);
    ui.settingsPanel.setShown("appRow", false);
  }
  info.onPlayer = (player) => (
    page.colors.replayPlayer(player),
    hitScoresUi.replayPlayer(player),
    reesabersUi.replayPlayer(player)
  );
  page.introSkip = ui.introSkip;
  page.pauser = new Pauser(settings, {
    playing,
    pause: () => song.pause(),
    seek,
    currentTime,
    duration,
    failTime: () =>
      page.load && page.load.replayInfo
        ? page.load.replayInfo.failTime || 0
        : 0,
    finish: () => {
      page.load!.finished = true;
      song.pause();
      playlist.startCountdown();
    },
  });
  page.random = ui.random;
  const mapsFolder = new MapsFolder(customLevels, {
    open: (local) => openPreview({ local }, { gesture: true }),
    edit: editLocal,
  });
  page.mapsFolder = mapsFolder;
  const startPage = new LazyStartPage(
    document.getElementById("startPage")!,
    {
      openQuery: (query) => openQuery(query),
      openPreview: (source, options) =>
        openPreview(source, { ...options, gesture: true }),
      openFiles: (files) => openFiles(files),
      random: () => page.random.fetch(true),
      editMap,
      editFiles,
      newMap: editNewMap,
      videoSong: (id) => new VideoSong(id),
      mapsFolder,
    },
    {
      icons: ICON_PATHS,
      parseReplayQuery,
      parseMapQuery,
      youtubeVideoId,
      apiUrl: getApiUrl,
      net,
      difficultyName,
      trending: trendingRules,
      randomShot,
      showShot,
    },
  );
  page.startPage = startPage;
  bsr.startPage = startPage;
  bsr.mapsFolder = mapsFolder;
  bsr.openLocal = (dir: DirEntry, watch = true) =>
    openPreview(
      { local: { dir, folder: dir.name, kind: "test", watch } },
      { gesture: true },
    );
  ui.settingsPanel.views.openLocalMaps = showLocalMaps;
  if (typeof VideoEncoder === "function") {
    const renderQueue = new RenderQueue(reactive, ui.notify);
    ui.settingsPanel.views.render = renderQueue;
    bsr.renderQueue = renderQueue;
  }
  const clip = new ClipTool({
    replay: renderable,
    currentTime,
    duration,
    span: () => [0, replayEnd(page.load)],
    pause: () => {
      if (page.song.playing) page.song.pause();
    },
    seek,
    aspect: viewAspect,
    title: () => fileName(titleOf(page.load!)),
    render: async (spec) =>
      (await import("../render/clip.ts")).renderClip(spec),
    changed: () => ui.updateShowControls(),
  });
  page.clip = clip;
  ui.clip = clip;
  bsr.clip = clip;
  mountClipLayer(document.getElementById("stage")!, clip);
  const inspect = new InspectTool(player, inspectActions);
  page.inspect = inspect;
  ui.inspect = inspect;
  bsr.inspect = inspect;
  mountInspectLayer(document.getElementById("stage")!, inspect);
  settings.onChange((values, key) => {
    if (key !== null && key !== "mapHotReload") return;
    const load = page.load;
    if (load && load.session && load.previewSource && load.previewSource.local)
      startLocalWatch(load);
  });
  page.loadBg = new LoadingBackground(
    document.getElementById("stage")!,
    document.getElementById("hudLayer"),
  );
  bsr.previewPassThrough = (on: boolean) => setPreviewPassThrough(on);
  bsr.previewNotes = (choice: string) => setPreviewNotes(choice);
  page.previewUi = new PreviewUi(
    ui,
    {
      difficulty: previewDifficulty,
      notes: setPreviewNotes,
      notesChoice: previewNotesChoice,
    },
    { stream: view.stream },
  );
  settings.onChange((values, key) => {
    const load =
      page.pending && page.pending.preview ? page.pending : page.load;
    if (key !== "zenWalls" || !load || !load.preview || !page.previewZen)
      return;
    if (load === page.pending) return zenReload();
    const walls = player.preview_zen();
    if (walls !== undefined && walls !== zenWallsCode()) zenReload();
  });
  const mapTools = new MapTools(
    new SeekSteps(mapViewStep),
    new Bookmarks(() => ui.timeline.element, {
      seek: (t) => ui.seek(t),
      duration,
    }),
    new EffectsToggle(settings, () => ui.openSettings("environment")),
  );
  page.mapTools = mapTools;
  ui.mapTools = mapTools;
  page.mapLeaderboard = new MapLeaderboard(ui, {
    target: previewTarget,
    open: openFromLeaderboard,
    current: mapViewScore,
    preview: backToMapPreview,
    prefetch: (id) => {
      if (held !== null || mapViewScore() === String(id)) return;
      prefetchScore(id, {
        mirror: false,
        until: currentTime() + READY_AHEAD + 2,
      });
    },
    href: (id) => {
      const mapView = mapViewOf();
      return mapView
        ? mapScoreUrl(mapView, id)
        : `?scoreId=${encodeURIComponent(id)}`;
    },
  });
  page.mapEdit = new MapEdit(ui, {
    href: mapEditHref,
    edit: editShown,
    prefetch: prefetchEditor,
  });
  ui.sceneWheel = mapViewWheel;
  ui.timeline.extraLabel = (x) => mapTools.bookmarks.near(x);
  settings.onChange(
    (values, key) =>
      (key === null || key === "mapBookmarks") &&
      inMapView() &&
      page.load!.session &&
      mapTools.bookmarks.set(
        (bsr.bookmarks as never[]) || [],
        !!settings.get("mapBookmarks"),
      ),
  );
  page.media = new MediaSession({
    togglePlay,
    seek,
    currentTime,
    duration,
    speed: () => song.speed,
    skipSeconds: () => settings.num("skipSeconds"),
    next: () => {
      if (playlist.active) playlist.next();
      else if (page.historyIndex < page.historyLength - 1) history.forward();
      else page.random.fetch(true);
    },
    previous: async () => {
      if (playlist.active) {
        if (await playlist.previous()) return;
      } else if (page.historyIndex > 0) {
        history.back();
        return;
      }
      if (page.load && page.load.session) seek(0);
    },
  });
  const speed = params.get("speed");
  if (speed && parseFloat(speed) >= 0 && parseFloat(speed) <= 200) {
    page.speedFromUrl = true;
    ui.speedHandler(parseFloat(speed) / 100);
  }
  listenToInput();
}
