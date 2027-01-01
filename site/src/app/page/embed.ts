// The page as an embedder drives it (docs/postmessage_protocol.md).
import {
  EmbedControl,
  type Config,
  type Source,
  type Transport,
} from "../embed/embed.ts";
import { Showcase } from "../embed/showcase.ts";
import { topScoreId } from "../embed/top-replay.ts";
import {
  compilationState,
  openCompilation,
  startCompilations,
  stopCompilation,
} from "./compilation.ts";
import { inspectionState, openInspection } from "./inspection.ts";
import { startLive, leaveLive } from "./live-view.ts";
import { newLoad, seek, userGesture } from "./loads.ts";
import { openPlaylist, openPreview, showStartPage } from "./navigation.ts";
import { setPreviewNotes } from "./preview.ts";
import {
  bsr,
  currentTime,
  duration,
  page,
  params,
  settings,
  type Load,
} from "./state.ts";
import { canvas } from "./canvas.ts";

type PreviewSourceOf = Extract<Source, { kind: "preview" }>;

function embedState() {
  const { load, liveView, song, showcase } = page;
  const models = bsr.customModels as
    { snapshot(kind: string): unknown } | undefined;
  return {
    status: bsr.error
      ? "error"
      : load
        ? load.ready
          ? "ready"
          : "loading"
        : page.compilationLoading
          ? "loading"
          : liveView
            ? liveView.status || "waiting"
            : "idle",
    source: page.embeddedSource,
    ready: !!(load && load.ready),
    playing: !!(load && load.started && song && song.playing),
    time: currentTime(),
    duration: duration(),
    rate: song ? song.speed : 1,
    audioBlocked: !!(song && song.context.state !== "running"),
    error: bsr.error || liveView?.error || null,
    live: liveView
      ? { playerId: liveView.playerId, status: liveView.status || null }
      : null,
    showcase: showcase ? showcase.state() : null,
    compilation: compilationState(),
    inspection: inspectionState(),
    preview: page.embeddedPreview,
    sabers: models?.snapshot("saber") || null,
    notes: models?.snapshot("note") || null,
    walls: models?.snapshot("wall") || null,
  };
}

export function embedCamera() {
  const c = page.embeddedCamera;
  const cameras = page.cameras;
  if (!c || !cameras) return;
  cameras.rawHead = c.mode === "raw";
  cameras.setPov(c.mode !== "free", true);
  if (c.mode === "free") cameras.setPose(c);
  cameras.applyFpv();
}

function embedTransport(value: Transport) {
  const { ui, liveView, song } = page;
  Object.assign(page.embeddedTransport, value);
  if (value.volume !== undefined)
    settings.setPage({ volume: String(value.volume) });
  if (value.hitsoundVolume !== undefined)
    settings.setPage({ hitSoundMix: String(value.hitsoundVolume) });
  if (value.rate !== undefined) ui.speedHandler(value.rate);
  if (liveView && value.playing !== undefined) {
    liveView.userPaused = !value.playing;
    if (!value.playing) liveView.following = false;
  }
  const load = page.load;
  if (!load) return;
  if (value.time !== undefined) {
    if (load.started) seek(value.time);
    else load.startTime = value.time;
  }
  if (value.playing === false) {
    load.gesture = false;
    if (song.playing) song.pause();
  } else if (value.playing === true) {
    load.gesture = true;
    if (load.started) {
      if (!liveView || !liveView.holding) song.resume();
    } else if (load.ready) userGesture();
  }
}

// With `replay: 'beatleader'`: its map's #1 BeatLeader replay, else the preview.
async function openPreviewSource(
  source: PreviewSourceOf,
  startTime = 0,
): Promise<Load | null> {
  const lookup = ++page.previewLookups;
  page.embeddedPreview = {
    replay: source.replay || null,
    replayAvailable: source.replay ? null : false,
  };
  if (source.replay === "beatleader") {
    const scoreId = await topScoreId(
      source.source,
      source.difficulty,
      source.mode,
    ).catch(() => null);
    if (lookup !== page.previewLookups) return null;
    page.embeddedPreview.replayAvailable = !!scoreId;
    if (scoreId) {
      page.currentSource = { scoreId };
      return newLoad(
        (loader) => loader.loadScore(scoreId, { countWatch: false }),
        { startTime },
      );
    }
  }
  return openPreview(source.source, {
    mode: source.mode,
    difficulty: source.difficulty,
    startTime,
    updateUrl: false,
  });
}

function embedLoad(source: Source | null, startTime = 0): Promise<void> | void {
  page.embeddedSource = source;
  if (source?.kind !== "preview") {
    page.previewLookups++;
    page.embeddedPreview = null;
  }
  if (source?.kind !== "compilation") stopCompilation();
  if (source === null) {
    leaveLive();
    showStartPage();
    canvas.style.visibility = "hidden";
    return;
  }
  page.currentSource =
    source.kind === "score"
      ? { scoreId: source.scoreId }
      : source.kind === "link"
        ? { link: source.link }
        : null;
  switch (source.kind) {
    case "compilation":
      return openCompilation({
        path: source.path,
        clip: source.clip,
        loop: source.loop,
      }).then(embedCamera);
    case "anticheat":
      return openInspection({
        path: source.path,
        mark: source.mark ?? null,
      }).then(embedCamera);
    case "tarf":
      newLoad((loader) => loader.loadTarfUrl(source.path, source.map), {
        startTime,
      });
      break;
    case "link":
      newLoad((loader) => loader.loadLink(source.link), { startTime });
      break;
    case "score":
      newLoad(
        (loader) => loader.loadScore(source.scoreId, { countWatch: false }),
        { startTime },
      );
      break;
    case "files":
      newLoad((loader) => loader.loadUrls(source.map, source.bsor), {
        startTime,
      });
      break;
    case "playlist":
      openPlaylist(source.playlist);
      break;
    case "preview":
      return openPreviewSource(source, startTime).then(embedCamera);
    case "live":
      return startLive(source.playerId);
    case "taLive":
      return startLive(source.playerId, {
        socket: source.socket,
        delay: source.delay,
      });
  }
  embedCamera();
}

async function embedConfigure(config: Config) {
  if (config.compositor)
    throw new Error(
      "open /?compositor=1 to configure compositor players and views",
    );
  if (config.settings) settings.setPage(config.settings);
  if (config.view) {
    if (config.view.hideUI !== undefined)
      document.documentElement.classList.toggle(
        "embed-hide-ui",
        config.view.hideUI,
      );
    if (config.view.camera) page.embeddedCamera = config.view.camera;
    if (config.view.zen !== undefined) {
      if ("source" in config) page.previewZen = config.view.zen;
      else setPreviewNotes(config.view.zen ? "zen" : "cut");
    }
  }
  if ("source" in config) {
    page.showcase.stop();
    delete page.embeddedTransport.time;
    await embedLoad(config.source!, config.transport?.time || 0);
  }
  if ("showcase" in config) {
    if (config.showcase) {
      stopCompilation();
      settings.setPage({ loopReplays: false });
      page.showcase.configure(config.showcase);
    } else page.showcase.stop();
  }
  embedCamera();
  if (config.transport) embedTransport(config.transport);
}

export function startEmbed(initialConfig: Config | null): EmbedControl {
  startCompilations();
  page.showcase = new Showcase({
    open: async (
      map: {
        source: PreviewSourceOf["source"];
        mode?: string;
        difficulty?: string;
        replay?: "beatleader";
        start?: number;
      },
      lightshow: boolean,
    ) => {
      page.embeddedSource = {
        kind: "preview",
        source: map.source,
        mode: map.mode,
        difficulty: map.difficulty,
      };
      page.previewZen = lightshow;
      if (lightshow && !("zenWalls" in settings.page))
        settings.setPage({ zenWalls: "nonInteractable" });
      const load = await openPreviewSource(
        { ...page.embeddedSource, replay: lightshow ? undefined : map.replay },
        map.start || 0,
      );
      if (!load) return null;
      load.gesture = page.embeddedTransport.playing !== false;
      embedCamera();
      return {
        load: load,
        replayAvailable: map.replay
          ? page.embeddedPreview!.replayAvailable
          : undefined,
      };
    },
    pause: () => page.song.pause(),
    time: currentTime,
    duration,
    changed: (current: object) =>
      page.embedControl &&
      page.embedControl.emit({ type: "replayx:showcase-map", ...current }),
  });
  const control = new EmbedControl({
    configure: embedConfigure,
    transport: embedTransport,
    state: embedState,
    initialConfig,
    features: ["compilation", "playerEnvironment", "anticheat", "sealedSabers"],
    settings: () => ({ ...settings.settings }),
    goLive: () => {
      embedTransport({ playing: true });
      if (page.liveView) page.liveView.goLive();
    },
    stop: () => {
      page.showcase.stop();
      embedLoad(null);
    },
    clip: (index, time) => {
      if (!page.compilation.active)
        throw new Error("no compilation is playing");
      page.compilation.go(index, time);
    },
    inspect: (open) => {
      if (!open) page.inspect.close();
      else if (!page.inspect.available)
        throw new Error("no replay to inspect is loaded");
      else page.inspect.start();
    },
    controlled: () => {
      // The page in charge decides what shows: no start page, no random replay at the end.
      if (page.startPage.visible) page.startPage.hide();
      if (params.get("random") !== "1")
        settings.setPage({ autoplayRandomScore: false });
    },
  });
  page.embedControl = control;
  bsr.embed = control;
  setInterval(() => {
    page.showcase.tick();
    control.emit({ type: "replayx:state", ...embedState() });
  }, 250);
  return control;
}
