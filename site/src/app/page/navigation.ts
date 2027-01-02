// What the page opens and the URL and history that follow it (its own history navigation: no SvelteKit router).
import { mountAppLinkFrame } from "../../islands/page/page-view.svelte.ts";
import { openCompilation } from "./compilation.ts";
import { openInspection } from "./inspection.ts";
import { pageMeta } from "../chrome/info.ts";
import {
  loadOf,
  parsePlaylistId,
  previewQuery,
  sameMapView,
} from "../load/query.ts";
import { fail, hideError } from "./errors.ts";
import { leaveLive } from "./live-view.ts";
import { dropPending, newLoad } from "./loads.ts";
import {
  mapViewLoad,
  mapViewOf,
  openMapScore,
  stopLocalWatch,
  swapsFrom,
} from "./map-view.ts";
import {
  bsr,
  currentTime,
  gameSettings,
  page,
  params,
  recordedSaber,
  type CurrentSource,
  type Load,
  type PreviewSource,
} from "./state.ts";

export const REPLAY_URL_PARAMS = [
  "scoreId",
  "link",
  "is",
  "hm",
  "playerID",
  "id",
  "hash",
  "difficulty",
  "mode",
  "context",
  "time",
  "speed",
  "jd",
  "mapLink",
  "songLink",
  "playlist",
  "map",
  "bsor",
  "t",
  "live",
  "tarfPath",
  "tarfpath",
  "taLive",
  "taSocket",
  "liveSource",
  "livesource",
  "playerId",
  "playerid",
  "scoreIdBL",
  "replayUrl",
  "characteristic",
  "acFile",
  "acMark",
];

const inFrame = () => window.location !== window.parent.location;

export function pushHistory(url: string, replace: boolean, state: object = {}) {
  if (replace || inFrame())
    history.replaceState({ ...history.state, ...state }, "", url);
  else {
    page.historyIndex++;
    page.historyLength = page.historyIndex + 1;
    history.pushState({ ...state, replayIndex: page.historyIndex }, "", url);
  }
}

function replayUrl(source: CurrentSource): string {
  const params = new URLSearchParams(location.search);
  REPLAY_URL_PARAMS.forEach((name) => params.delete(name));
  const replayParam = source.scoreId
    ? "scoreId=" + encodeURIComponent(source.scoreId)
    : source.link
      ? "link=" + encodeURI(source.link)
      : "";
  const playlistParam =
    source.playlistId && source.playlistId !== "local"
      ? "playlist=" + encodeURIComponent(source.playlistId)
      : "";
  const query = [playlistParam, replayParam, params.toString()]
    .filter(Boolean)
    .join("&");
  return location.pathname + (query ? "?" + query : "");
}

export function openReplay(
  source: CurrentSource,
  {
    updateUrl = true,
    replaceUrl = false,
    auto = false,
    startTime = 0,
    countWatch = !auto,
  }: {
    updateUrl?: boolean;
    replaceUrl?: boolean;
    auto?: boolean;
    startTime?: number;
    countWatch?: boolean;
  } = {},
) {
  if (updateUrl)
    pushHistory(replayUrl(source), replaceUrl, {
      playlistItemId: source.playlistItemId,
      playlistEntry: source.playlistEntry,
    });
  page.currentSource = source;
  page.playlist.onReplayUnload({ ...source, auto });
  if (source.scoreId)
    newLoad(
      (loader) =>
        loader.loadScore(source.scoreId!, {
          countWatch: countWatch && !gameSettings,
        }),
      { startTime },
    );
  else newLoad((loader) => loader.loadLink(source.link!), { startTime });
}

interface HostOpen {
  live?: string;
  preview?:
    { id?: string; hash?: string; difficulty?: string; mode?: string } | string;
  playlist?: string;
  scoreId?: string;
  link?: string;
  time?: number;
}

function hostQuery(request: HostOpen): URLSearchParams {
  const params = new URLSearchParams();
  const set = (k: string, v: unknown) =>
    v !== undefined && v !== null && v !== "" && params.set(k, String(v));
  if (request.live) {
    set("live", request.live);
    return params;
  }
  if (request.preview && typeof request.preview === "object") {
    if (request.preview.id) set("id", request.preview.id);
    else set("hash", request.preview.hash);
    set("difficulty", request.preview.difficulty);
    set("mode", request.preview.mode);
  } else {
    set("playlist", request.playlist);
    if (request.scoreId) set("scoreId", request.scoreId);
    else set("link", request.link);
  }
  if (request.time! > 0) set("time", Math.round(request.time!));
  return params;
}

// A live view holds its socket and UI for the page's life: entering or leaving one in the overlay reloads the page.
function reloadInOverlay(target: URLSearchParams) {
  const overlay = page.overlay;
  const url = new URL(location.pathname, location.href);
  params.forEach(
    (v, k) =>
      !REPLAY_URL_PARAMS.includes(k) &&
      !["overlayMode", "overlayHost", "autoplay"].includes(k) &&
      url.searchParams.set(k, v),
  );
  target.forEach((v, k) => url.searchParams.set(k, v));
  if (overlay.mode === "collapsed" || overlay.mode === "expanded")
    url.searchParams.set("overlayMode", overlay.mode);
  if (overlay.hostOrigin)
    url.searchParams.set("overlayHost", overlay.hostOrigin);
  url.searchParams.set("autoplay", "true");
  location.replace(url.href);
}

// The host only sends `open` on a user's click: it counts as the gesture.
export function openFromHost(request: HostOpen) {
  const query = hostQuery(request);
  const target = loadOf(query);
  if (!target) return;
  const startTime = request.time! > 0 ? request.time! / 1000 : 0;
  const liveView = page.liveView;
  if (target.kind === "live" || liveView) {
    if (target.kind !== "live" || !liveView || !liveView.shows(target.playerId))
      return reloadInOverlay(query);
    liveView.goLive();
  } else if (target.kind === "preview") {
    openPreview(target.source, {
      difficulty: target.difficulty,
      mode: target.mode,
      gesture: true,
      startTime,
    });
    return;
  } else if (target.kind === "score" || target.kind === "link") {
    const playlistId = target.playlist
      ? parsePlaylistId(target.playlist)
      : null;
    openReplay(
      {
        scoreId: target.kind === "score" ? target.scoreId : undefined,
        link: target.kind === "link" ? target.link : undefined,
        playlistId: playlistId || undefined,
      },
      { startTime },
    );
  } else if (target.kind === "playlist") {
    openPlaylist(parsePlaylistId(target.playlist));
  } else {
    return;
  }
  page.hadGesture = true;
  if (page.load) page.load.gesture = true;
}

export function closeFromHost() {
  if (page.load && page.load.started && page.song.playing) page.song.pause();
  leaveLive();
}

// The watch counts when the viewer clicked it, not when a countdown ran out.
export function openScore(id: string | number, countWatch = false) {
  openReplay({ scoreId: String(id) }, { countWatch });
  page.load!.gesture = true;
}

export function openPlaylist(id: string | null) {
  if (!id) return;
  const url = new URL(location.href);
  REPLAY_URL_PARAMS.forEach((p) => url.searchParams.delete(p));
  url.searchParams.set("playlist", id);
  history.pushState(null, "", url);
  page.currentSource = null;
  page.playlist.open(id);
}

export function openQuery(q: {
  kind: string;
  scoreId?: string;
  link?: string;
  id?: string;
  query?: string;
}) {
  if (q.kind === "score") return openScore(q.scoreId!, true);
  if (q.kind === "link") {
    openReplay({ link: q.link });
    page.load!.gesture = page.hadGesture = true;
    return;
  }
  if (q.kind === "playlist") return openPlaylist(q.id!);
  if (q.kind === "page") location.assign(location.pathname + "?" + q.query);
}

export function showStartPage() {
  leaveLive();
  dropPending();
  if (page.load) page.load.loader.abort();
  stopLocalWatch();
  page.load = null;
  bsr.load = null;
  page.loadBg.show(false);
  try {
    page.song.pause();
  } catch {}
  page.song.release();
  page.player.reset("", "");
  page.ui.reset();
  page.info.reset();
  page.colors.recordedColors();
  page.hitScoresUi.recordedProfile();
  page.switches.recordedEffects();
  page.switches.recordedEnvironment();
  recordedSaber(null);
  page.introSkip.reset();
  page.random.reset();
  page.hitSounds.reset();
  page.cinema.reset();
  page.switches.reset();
  page.mapSettings.newLoad();
  page.previewUi.load(false);
  page.gameView.setPreview(false);
  page.cameras.setPreview(false);
  mapViewLoad(null);
  page.currentSource = null;
  page.playlist.onReplayUnload({});
  bsr.error = undefined;
  hideError();
  pageMeta();
  if (!page.embedControl?.controlled) page.startPage.show();
}

export function openFiles(files: File[]) {
  const compilation = files.find((f) => /\.bkmc$/i.test(f.name));
  if (compilation) {
    page.hadGesture = true;
    compilation
      .arrayBuffer()
      .then((buffer) => openCompilation({ bytes: new Uint8Array(buffer) }));
    return;
  }
  const anticheat = files.find((f) => /\.(bkacr|bkaccmp|bkacf)$/i.test(f.name));
  if (anticheat) {
    page.hadGesture = true;
    anticheat
      .arrayBuffer()
      .then((buffer) => openInspection({ bytes: new Uint8Array(buffer) }));
    return;
  }
  const bsor = files.find((f) => /\.(bsor(temp)?|tarf)$/i.test(f.name));
  const zip = files.find((f) => /\.zip$/i.test(f.name));
  const bplist = files.find((f) => /\.(bplist|bsorlist)$/i.test(f.name));
  if (!bsor && bplist) {
    page.playlist
      .openFile(bplist)
      .catch((e) => fail(`Could not read ${bplist.name}: ${e.message || e}`));
    return;
  }
  if (!bsor && zip) {
    openPreview({ file: zip }, { gesture: true });
    return;
  }
  if (!bsor) {
    fail(
      "Drop a .bsor or .tarf replay, a .bkmc compilation, a .bkacr, .bkaccmp or .bkacf anticheat file, a map .zip or a .bplist / .bsorlist playlist",
    );
    return;
  }
  page.currentSource = null;
  page.playlist.onReplayUnload({});
  newLoad((loader) => loader.loadFiles(bsor, zip));
  page.load!.gesture = true;
}

export interface PreviewOptions {
  difficulty?: string | null;
  mode?: string | null;
  updateUrl?: boolean;
  replaceUrl?: boolean;
  gesture?: boolean;
  startTime?: number;
  hash?: string | null;
  swap?: boolean;
}

export function openPreview(
  source: PreviewSource,
  {
    difficulty = null,
    mode = null,
    updateUrl = true,
    replaceUrl = false,
    gesture = false,
    startTime = 0,
    hash = null,
    swap = false,
  }: PreviewOptions = {},
): Load {
  const query = source.file
    ? null
    : source.leaderboard || source.local
      ? ""
      : previewQuery(source, difficulty, mode);
  if (updateUrl && query !== null) {
    const params = new URLSearchParams(location.search);
    REPLAY_URL_PARAMS.forEach((name) => params.delete(name));
    const all = [query, params.toString()].filter(Boolean).join("&");
    pushHistory(location.pathname + (all ? "?" + all : ""), replaceUrl);
  }
  page.currentSource = null;
  page.playlist.onReplayUnload({});
  const mapView = {
    source,
    hash: source.hash || hash || null,
    difficulty,
    mode,
  };
  const load = newLoad(
    (loader) =>
      loader.loadPreview(source, {
        mode,
        difficulty,
        passThrough: page.previewPassThrough,
        zen: page.previewZen,
      }),
    { preview: true, startTime, mapView, swap: swap && swapsFrom(mapView) },
  );
  load.previewSource = source;
  if (gesture) {
    page.hadGesture = true;
    load.gesture = true;
  }
  return load;
}

export function previewDifficulty(mode: string, difficulty: string) {
  const load = page.load;
  if (!load || !load.preview) return;
  const preview = load.loader.preview;
  const source = load.previewSource;
  if (!source) return;
  const s =
    source.leaderboard && preview && preview.hash
      ? { hash: preview.hash }
      : source;
  openPreview(s, {
    mode,
    difficulty,
    replaceUrl: true,
    updateUrl: !s.file,
    gesture: true,
  });
}

export function goHome(event?: MouseEvent) {
  if (
    event &&
    (event.button !== 0 ||
      event.ctrlKey ||
      event.metaKey ||
      event.shiftKey ||
      event.altKey)
  )
    return;
  if (event) event.preventDefault();
  page.historyIndex++;
  page.historyLength = page.historyIndex + 1;
  history.pushState({ replayIndex: page.historyIndex }, "", location.pathname);
  showStartPage();
}

export function onPopState(event: PopStateEvent) {
  const params = new URLSearchParams(location.search);
  const scoreId = params.get("scoreId");
  const link = params.get("link");
  page.historyIndex = (event.state && event.state.replayIndex) || 0;
  const target = loadOf(params);
  const view =
    target && (target.kind === "mapScore" || target.kind === "preview")
      ? {
          source: target.source,
          hash: target.source.hash || null,
          difficulty: target.difficulty,
          mode: target.mode,
        }
      : null;
  const carried = view && sameMapView(mapViewOf(), view) ? currentTime() : 0;
  if (target && target.kind === "mapScore") {
    const load = openMapScore(target.scoreId, view!, {
      updateUrl: false,
      startTime: carried,
    });
    if (carried) load.gesture = true;
  } else if ((scoreId || link) && !params.get("map")) {
    const state = event.state || {};
    openReplay(
      {
        scoreId: scoreId || undefined,
        link: link || undefined,
        playlistId: params.get("playlist") || undefined,
        playlistItemId: state.playlistItemId,
        playlistEntry: state.playlistEntry,
      },
      { updateUrl: false },
    );
  } else if (target && target.kind === "preview") {
    openPreview(target.source, {
      difficulty: target.difficulty,
      mode: target.mode,
      updateUrl: false,
      startTime: carried,
      gesture: !!carried,
      swap: !!view && sameMapView(mapViewOf(), view),
    });
  } else if (!target && !params.get("env") && !page.overlay.enabled) {
    showStartPage();
  } else {
    location.reload();
  }
}

export function copyUrl(withTime: boolean, withCamera: boolean): string {
  const now = new URLSearchParams(location.search);
  if (page.liveView && now.get("live"))
    return `${location.origin}${location.pathname}?live=${encodeURIComponent(now.get("live")!)}`;
  const params = new URLSearchParams();
  [
    "scoreId",
    "link",
    "map",
    "bsor",
    "id",
    "hash",
    "mapLink",
    "playerID",
    "difficulty",
    "mode",
    "context",
    "env",
    "forceFpv",
    "whole",
    "mirror",
    "playlist",
  ].forEach((k) => now.get(k) !== null && params.set(k, now.get(k)!));
  const jd = page.gameView.urlParam();
  if (jd && jd !== "-") params.set("jd", jd);
  let link = `${location.origin}${location.pathname}?${params.toString()}`;
  if (withCamera) link += "&" + page.cameras.positionQuery();
  if (withTime)
    link += `&time=${Math.round(currentTime() * 1000)}&speed=${Math.round(page.ui.baseSpeed * 100)}`;
  return link;
}

// The query that opens `load` again as the page shows it (copyUrl's switches, the camera's place): null for files.
export function reopenQuery(load: Load): string | null {
  const opened = load.loader.opened;
  if (!opened) return null;
  const query = new URLSearchParams(opened);
  const now = new URLSearchParams(location.search);
  for (const name of ["env", "forceFpv", "whole", "mirror"]) {
    const value = now.get(name);
    if (value !== null) query.set(name, value);
  }
  const jd = page.gameView.urlParam();
  if (jd && jd !== "-") query.set("jd", jd);
  return `${query}&${page.cameras.positionQuery()}`;
}

// Nothing took the beatleader-replays:// link within 3 s (the window kept its focus): a notice with the app's page.
const APP_LINK = "beatleader-replays://open";
const APP_PAGE = "https://beatleader.com/app";
function appleMobile(): boolean {
  const userAgent = navigator.userAgent || "";
  return (
    /\b(iPad|iPhone|iPod)\b/.test(userAgent) ||
    (/\bMacintosh\b/.test(userAgent) && navigator.maxTouchPoints > 1)
  );
}
export function appLinksOffered(): boolean {
  return !appleMobile() && !page.overlay.enabled;
}
export function openInApp() {
  const url = new URL(copyUrl(true, true));
  if (!loadOf(url.searchParams)) {
    page.ui.notify(
      page.load
        ? "A local file: open it in the app itself"
        : "Nothing to open yet",
      "folder-open",
    );
    return;
  }
  if (page.song.playing) page.song.pause();
  const frame = page.view.appFrame || mountAppLinkFrame(page.view);
  const onBlur = () => {
    clearTimeout(timer);
    window.removeEventListener("blur", onBlur);
  };
  const timer = setTimeout(() => {
    window.removeEventListener("blur", onBlur);
    page.ui.notify("Nothing opened?", "up-right", {
      text: "Get the app",
      href: APP_PAGE,
    });
  }, 3000);
  window.addEventListener("blur", onBlur);
  bsr.appLink = `${APP_LINK}?${url.search.slice(1)}`;
  try {
    frame.contentWindow!.location.href = bsr.appLink as string;
  } catch {
    // a browser that throws for a scheme nothing handles: the notice follows
  }
}
