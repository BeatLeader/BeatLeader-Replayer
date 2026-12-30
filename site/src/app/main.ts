// The page's startup: the player, the song, the chrome and the page's modules, then the load the URL names.
import { setUp } from "./page/setup.ts";
import { mountPageTexts, PageView } from "../islands/page/page-view.svelte.ts";
import { wasm } from "./early.ts";
import { startupConfig, type Config } from "./embed/embed.ts";
import { Player } from "./pkg/bsr_web.js";
import { loadOf, parsePlaylistId } from "./load/query.ts";
import { currentUser } from "./net/net.ts";
import { canvas, firefoxFastCanvas, fitCanvas, webKit } from "./page/canvas.ts";
import { atEditorPath, editFromUrl } from "./page/edit-mode.ts";
import { startEmbed } from "./page/embed.ts";
import { loadEnvironment } from "./page/environment.ts";
import {
  deviceLostNow,
  fail,
  guardPlayer,
  hideStartGuard,
} from "./page/errors.ts";
import { startLive } from "./page/live-view.ts";
import { newLoad } from "./page/loads.ts";
import { renderFrame } from "./page/no-frames.ts";
import { startLoop } from "./page/loop.ts";
import { openMapScore } from "./page/map-view.ts";
import { openPreview } from "./page/navigation.ts";
import { openCompilation } from "./page/compilation.ts";
import { openInspection } from "./page/inspection.ts";
import type { RenderOptions } from "./render/render.ts";
import {
  bsr,
  CAPTURE_FROZEN_FRAMES,
  benchFps,
  diag,
  gameSettings,
  held,
  mark,
  page,
  params,
  settings,
  timeParam,
  view,
} from "./page/state.ts";

if (view.stream) document.documentElement.classList.add("stream");
if (["1", "true"].includes(params.get("hideUI")!))
  document.documentElement.classList.add("embed-hide-ui");
page.view = new PageView();

const FRAME_START_PAGE_DELAY_MS = 3000;

function openFirst(configPath: string | null, configError: string | null) {
  const startTime = timeParam || 0;
  const playlistId = parsePlaylistId(params.get("playlist") || "");
  const state = history.state || {};
  if (!configPath && (params.get("scoreId") || params.get("link"))) {
    page.currentSource = {
      scoreId: params.get("scoreId") || undefined,
      link: params.get("link") || undefined,
      playlistId: playlistId || undefined,
      playlistItemId: state.playlistItemId,
      playlistEntry: state.playlistEntry,
    };
  }
  if (playlistId && !configPath) page.playlist.open(playlistId);
  const target = loadOf(params);
  const link = params.get("link") || params.get("replayUrl") || "";
  const compilation =
    params.get("bkmc") || (/\.bkmc(?:[?#]|$)/i.test(link) ? link : null);
  const anticheat =
    params.get("acFile") ||
    (/\.(bkacr|bkaccmp|bkacf)(?:[?#]|$)/i.test(link) ? link : null);
  if (!configPath) page.embeddedSource = target as typeof page.embeddedSource;
  if (configPath) {
    // the configuration (or the page that sent it) chooses what plays
  } else if (compilation) {
    const clip = parseInt(params.get("clip") || "", 10);
    page.embeddedSource = { kind: "compilation", path: compilation };
    openCompilation({
      path: new URL(compilation, location.href).href,
      clip: Number.isFinite(clip) ? clip : undefined,
      loop: params.get("loop") !== "false",
    });
  } else if (anticheat) {
    const at = parseFloat(params.get("acMark") || "");
    page.embeddedSource = { kind: "anticheat", path: anticheat };
    openInspection({
      path: new URL(anticheat, location.href).href,
      mark: Number.isFinite(at) ? at : null,
    });
  } else if (target && target.kind === "taLive") {
    startLive(target.playerId, { socket: target.socket || undefined });
  } else if (target && target.kind === "tarf") {
    newLoad((loader) => loader.loadTarfUrl(target.path, target.map), {
      startTime,
    });
  } else if (target && target.kind === "live") {
    startLive(target.playerId);
  } else if (target && target.kind === "mapScore") {
    openMapScore(
      target.scoreId,
      {
        source: target.source,
        hash: target.source.hash || null,
        difficulty: target.difficulty,
        mode: target.mode,
      },
      { updateUrl: false, startTime },
    );
  } else if (target && target.kind === "score") {
    newLoad(
      (loader) =>
        loader.loadScore(target.scoreId, {
          countWatch: !gameSettings && !renderFrame,
        }),
      { startTime },
    );
  } else if (target && target.kind === "link") {
    newLoad((loader) => loader.loadLink(target.link), { startTime });
  } else if (params.get("map") && params.get("bsor")) {
    newLoad(
      (loader) => loader.loadUrls(params.get("map")!, params.get("bsor")!),
      { startTime },
    );
  } else if (target && target.kind === "playerScore") {
    newLoad(
      (loader) =>
        loader.loadPlayerScore(target, {
          countWatch: !gameSettings && !renderFrame,
        }),
      { startTime },
    );
  } else if (target && target.kind === "preview") {
    openPreview(target.source, {
      difficulty: target.difficulty,
      mode: target.mode,
      updateUrl: false,
    });
    if (startTime > 0) page.load!.startTime = startTime;
  } else {
    const env = params.get("env");
    if (env)
      loadEnvironment(env).then(
        () => mark("envLoaded"),
        (e) => fail(String(e)),
      );
    else if (!playlistId && !page.overlay.enabled) {
      // In a frame the parent usually sends its source right away: the start page only if it never does.
      if (window.parent === window) page.startPage.show();
      else
        setTimeout(() => {
          if (!page.embedControl?.controlled && !page.load && !page.liveView)
            page.startPage.show();
        }, FRAME_START_PAGE_DELAY_MS);
    }
  }
}

async function main() {
  const configPath = params.get("config");
  let initialConfig: Config | null = null;
  let configError: string | null = null;
  if (configPath) {
    try {
      initialConfig = await startupConfig(configPath, location.href);
      if (initialConfig.settings) settings.setPage(initialConfig.settings);
    } catch (e) {
      configError = `configuration: ${(e as Error).message || e}`;
    }
  }
  if (!navigator.gpu) {
    const ua = navigator.userAgent;
    fail(
      /Firefox/i.test(ua)
        ? "This player needs WebGPU, which is disabled in Firefox. Enable dom.webgpu.enabled in about:config and restart the browser."
        : /Chrome|Chromium/i.test(ua)
          ? "This player needs WebGPU, which is not available in this browser. Check chrome://gpu to see which required WebGPU features are missing and change flags accordingly."
          : "This player needs WebGPU, which this browser does not provide.",
    );
    return;
  }
  const hud = document.getElementById("hud")!;
  mountPageTexts(page.view, document.getElementById("loading")!, hud);
  if (diag) hud.style.display = "block";
  const exports = await wasm;
  mark("wasm");
  bsr.wasmMemoryMB = () =>
    Math.round(exports.memory.buffer.byteLength / 1048576);
  fitCanvas();
  let player: Player;
  try {
    const created = await Player.create(
      canvas,
      params.get("gpuLimits") === "default",
      firefoxFastCanvas(),
    );
    const device = created.gpu_device();
    if (device && device.lost)
      device.lost.then((info: GPUDeviceLostInfo) =>
        deviceLostNow(
          String((info && info.reason) || "unknown") +
            (info && info.message ? ": " + info.message : ""),
        ),
      );
    player = guardPlayer(created);
    page.player = player;
    (window as unknown as { __bsrReady: boolean }).__bsrReady = true;
    hideStartGuard();
  } catch (error) {
    const msg = String(error);
    const ua = navigator.userAgent;
    fail(
      /webgpu|adapter/i.test(msg)
        ? /Firefox/i.test(ua)
          ? `${msg} (On Firefox, make sure dom.webgpu.enabled is enabled in about:config.)`
          : /Chrome|Chromium/i.test(ua)
            ? `${msg} (Check chrome://gpu to see which required WebGPU features are missing and change flags accordingly.)`
            : msg
        : msg,
    );
    return;
  }
  bsr.player = player;
  try {
    bsr.limits = JSON.parse(player.device_limits());
  } catch {}
  // WebKit loses its GPU process on render bundles carrying the scene's draws (?bundles=0|1 overrides).
  const drawBundles = params.has("bundles")
    ? params.get("bundles") !== "0"
    : !webKit();
  bsr.drawBundles = drawBundles;
  player.set_draw_bundles(drawBundles);
  if (gameSettings) player.set_comparison(true);
  else
    currentUser().then((user) =>
      player.set_local_player_name(user?.player?.name || undefined),
    );
  // a game capture's freeze: its frozen frames before the shot
  if (held !== null && benchFps === null)
    player.set_capture_freeze(CAPTURE_FROZEN_FRAMES);
  bsr.adapter = player.adapter_info();
  bsr.renderVideo = async (options?: RenderOptions) =>
    (await import("./render/render.ts")).renderVideo(options);
  setUp(player);
  // what setUp's callbacks on settled promises start comes before the embed's start
  await Promise.resolve();
  if (renderFrame) {
    startLoop();
    const { serveFrame } = await import("./render/in-frame.ts");
    serveFrame(() => openFirst(null, null));
    return;
  }
  if (atEditorPath()) {
    startLoop();
    editFromUrl();
    return;
  }

  const control = startEmbed(initialConfig);
  await control.queue;
  if (configError) {
    fail(configError);
    control.emit({ type: "replayx:error", error: configError });
  }
  openFirst(configPath, configError);
  startLoop();
}

main();
