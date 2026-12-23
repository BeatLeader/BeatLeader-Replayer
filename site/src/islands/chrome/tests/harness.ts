// The chrome island in jsdom: +page.svelte rendered on the server as SvelteKit renders it, its modules built for the
// browser (Svelte's production or development compile), the Ui hydrating the server's markup over a stand-in page.
import "#lib/node-boot.ts";
import fs from "node:fs";
import { after, before } from "node:test";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { JSDOM } from "jsdom";
import { build, createServer } from "vite";
import type { UiActions } from "../types.ts";
import type { Ui as UiClass } from "../ui/ui.svelte.ts";
import type { PreviewUi as PreviewClass } from "../preview/preview.svelte.ts";
import type { MapLeaderboard as LeaderboardClass } from "../map-view/leaderboard.svelte.ts";

type Mode = "production" | "development";
interface Modules {
  Ui: typeof UiClass;
  PreviewUi: typeof PreviewClass;
  MapLeaderboard: typeof LeaderboardClass;
  Settings: new () => {
    settings: Record<string, unknown>;
    get(key: string): unknown;
    set(key: string, value: unknown): void;
  };
  // the engine's speed view at 1x and the server's copy of it (server.ts)
  speedView: () => string;
  serverSpeed: unknown;
  // the boot package's volume view at the defaults and the server's copy of it
  volumeView: () => unknown;
  serverVolume: unknown;
}

const site = fileURLToPath(new URL("../../../../", import.meta.url));
const cache = new URL(
  "../../../../node_modules/.cache/bsr-islands-test/chrome/",
  import.meta.url,
);
export const icons: Record<string, string> = JSON.parse(
  fs.readFileSync(
    new URL("../../../../../shared/icons.json", import.meta.url),
    "utf8",
  ),
);

export const pages = {} as Record<Mode, string>;
export const modules = {} as Record<Mode, Modules>;
export let dom: JSDOM;

async function renderPage(mode: Mode): Promise<string> {
  const env = process.env.NODE_ENV;
  process.env.NODE_ENV = mode;
  const cacheDir = fileURLToPath(new URL(`vite-${mode}`, cache));
  const server = await createServer({
    configFile: false,
    root: site,
    cacheDir,
    logLevel: "error",
    plugins: [svelte()],
    server: { middlewareMode: true, hmr: false },
    appType: "custom",
  });
  try {
    const { render } = await server.ssrLoadModule("svelte/server");
    const route = await server.ssrLoadModule("/src/routes/+page.server.ts");
    const { default: page } = await server.ssrLoadModule(
      "/src/routes/+page.svelte",
    );
    return render(page, { props: { data: await route.load({}) } }).body;
  } finally {
    await server.close();
    process.env.NODE_ENV = env;
  }
}

// The chrome's modules and settings.ts, bundled for the browser as the page's build compiles them
async function buildModules(mode: Mode): Promise<Modules> {
  const env = process.env.NODE_ENV;
  process.env.NODE_ENV = mode;
  try {
    const result = await build({
      configFile: false,
      root: site,
      logLevel: "error",
      mode,
      plugins: [svelte({ compilerOptions: { dev: mode === "development" } })],
      resolve: {
        conditions:
          mode === "development" ? ["development", "browser"] : ["browser"],
      },
      build: {
        write: false,
        minify: false,
        modulePreload: false,
        target: "esnext",
        rolldownOptions: {
          input: {
            ui: "src/islands/chrome/ui/ui.svelte.ts",
            preview: "src/islands/chrome/preview/preview.svelte.ts",
            leaderboard: "src/islands/chrome/map-view/leaderboard.svelte.ts",
            settings: "src/app/settings/settings.ts",
            server: "src/islands/chrome/server.ts",
            boot: "src/app/boot-pkg.ts",
            // the engine package the bar's map view rules run in (src/app/map-view/map-view.ts), started as early.js starts it
            engine: "src/app/pkg/bsr_web.js",
          },
          preserveEntrySignatures: "allow-extension",
          output: {
            entryFileNames: "[name].js",
            chunkFileNames: "chunks/[name]-[hash].js",
          },
        },
      },
    });
    const dir = new URL(`${mode}/`, cache);
    for (const file of (Array.isArray(result)
      ? result
      : "output" in result
        ? [result]
        : []
    ).flatMap((o) => o.output)) {
      if (file.type !== "chunk") continue;
      const target = new URL(file.fileName, dir);
      fs.mkdirSync(new URL(".", target), { recursive: true });
      fs.writeFileSync(target, file.code);
    }
    const load = (name: string) => import(new URL(`${name}.js`, dir).href);
    const [ui, preview, leaderboard, settings, engine, server, boot] =
      await Promise.all([
        load("ui"),
        load("preview"),
        load("leaderboard"),
        load("settings"),
        load("engine"),
        load("server"),
        load("boot"),
      ]);
    engine.initSync({
      module: fs.readFileSync(
        new URL("../../../app/pkg/bsr_web_bg.wasm", import.meta.url),
      ),
    });
    const volumeView = () => {
      const v = JSON.parse(
        boot.volume_levels(
          JSON.stringify({ volume: "0.3", musicMix: "1", hitSoundMix: "0.5" }),
        ),
      );
      const labels = {
        volume: boot.volume_label(v.master),
        musicMix: boot.volume_label(v.music),
        hitSoundMix: boot.volume_label(v.hits),
      };
      return {
        master: v.master,
        music: v.music,
        hits: v.hits,
        icon: boot.volume_icon(v.master),
        labels,
        delayLabel: boot.delay_label(0),
      };
    };
    return {
      Ui: ui.Ui,
      PreviewUi: preview.PreviewUi,
      MapLeaderboard: leaderboard.MapLeaderboard,
      Settings: settings.Settings,
      speedView: () => new engine.SpeedState().view(),
      serverSpeed: server.SERVER_SPEED,
      volumeView,
      serverVolume: server.SERVER_VOLUME,
    };
  } finally {
    process.env.NODE_ENV = env;
  }
}

class Observer {
  observe() {}
  disconnect() {}
}

// the chrome's intervals (the controls' activity, the random replay's watch) do not keep the test process alive
const setRepeating = globalThis.setInterval;
globalThis.setInterval = ((handler: () => void, ms?: number) =>
  setRepeating(handler, ms).unref()) as typeof setInterval;

before(async () => {
  pages.production = await renderPage("production");
  pages.development = await renderPage("development");
  dom = new JSDOM(
    '<!doctype html><html><head></head><body id="body" class="showControls"></body></html>',
    { url: "https://replays.example/?scoreId=1", pretendToBeVisual: true },
  );
  const window = dom.window;
  for (const name of [
    "Node",
    "Element",
    "HTMLElement",
    "HTMLInputElement",
    "HTMLSelectElement",
    "HTMLCanvasElement",
    "HTMLMediaElement",
    "Text",
    "Comment",
    "Event",
    "MouseEvent",
    "KeyboardEvent",
    "MutationObserver",
    "Image",
  ]) {
    Object.defineProperty(globalThis, name, {
      value: window[name as keyof typeof window],
      configurable: true,
      writable: true,
    });
  }
  // jsdom draws nothing and lays nothing out
  window.HTMLCanvasElement.prototype.getContext = (() =>
    new Proxy({}, { get: () => () => {} })) as never;
  const globals = {
    window,
    document: window.document,
    customElements: window.customElements,
    location: window.location,
    navigator: window.navigator,
    localStorage: window.localStorage,
    getComputedStyle: window.getComputedStyle.bind(window),
    requestAnimationFrame: window.requestAnimationFrame.bind(window),
    ResizeObserver: Observer,
    matchMedia: () => ({ matches: false, addEventListener() {} }),
    fetch: () => new Promise(() => {}),
  };
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, {
      value,
      configurable: true,
      writable: true,
    });
  Object.assign(window, {
    ResizeObserver: Observer,
    matchMedia: globals.matchMedia,
  });
  modules.production = await buildModules("production");
  modules.development = await buildModules("development");
});

after(() => dom?.window.close());

export const $ = (selector: string) =>
  dom.window.document.querySelector(selector) as HTMLElement;

export interface Page {
  ui: UiClass;
  calls: unknown[][];
  settings: InstanceType<Modules["Settings"]>;
}

// the page's startup over the server's markup: the Ui hydrates the chrome's roots
export function startup(
  mode: Mode,
  fresh = true,
  stored: Record<string, unknown> = {},
): Page {
  const document = dom.window.document;
  if (fresh) document.body.innerHTML = pages[mode];
  localStorage.setItem("settings", JSON.stringify(stored));
  const calls: unknown[][] = [];
  const log =
    (name: string, value?: unknown) =>
    (...args: unknown[]) => {
      calls.push([name, ...args]);
      return value;
    };
  const { Ui, Settings } = modules[mode];
  const settings = new Settings();
  const player = {
    replay_status: () => '{"framesReceived":1}',
    timeline: () => "{}",
    time_to_beat: (t: number) => t * 2,
    beat_to_time: (b: number) => b / 2,
    object_span: () => new Float32Array([10, 100]),
  };
  const actions: UiActions = {
    loaded: () => true,
    playing: () => false,
    finished: () => false,
    togglePlay: log("togglePlay"),
    restart: log("restart"),
    seek: log("seek"),
    holdForScrub: log("holdForScrub"),
    currentTime: () => 12,
    duration: () => 120,
    setSpeed: log("setSpeed"),
    setVolume: log("setVolume"),
    openFiles: log("openFiles"),
    copyUrl: log(
      "copyUrl",
      "https://replays.example/?scoreId=1",
    ) as UiActions["copyUrl"],
    openInApp: log("openInApp"),
    previous: log("previous"),
    next: log("next"),
    openScore: log("openScore"),
    randomLoaded: () => false,
    playlistActive: () => false,
    backToPreview: log("backToPreview"),
    home: log("home"),
  };
  const ui = new Ui(player as never, settings as never, actions, icons);
  return { ui, calls, settings };
}

export const click = (el: Element, init: MouseEventInit = {}) =>
  el.dispatchEvent(
    new dom.window.MouseEvent("click", {
      bubbles: true,
      cancelable: true,
      button: 0,
      ...init,
    }),
  );
export const key = (keyCode: number, init: KeyboardEventInit = {}) =>
  dom.window.document.dispatchEvent(
    new dom.window.KeyboardEvent("keydown", {
      bubbles: true,
      keyCode,
      ...init,
    } as KeyboardEventInit),
  );
// an icon's last path, as markup or as the DOM serializes it
export const lastPath = (markup: string) =>
  [...markup.matchAll(/ d="([^"]+)"/g)].at(-1)![1];
export const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
