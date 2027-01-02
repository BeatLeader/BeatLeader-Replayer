// The settings panel island in jsdom: +page.svelte rendered on the server as SvelteKit renders it, the island's chunks
// as the page's client build makes them (vite.client.ts), loaded through ./lazy.ts over main.ts's startup (the page's
// own settings.ts store, icons and the page scripts' writes into the panel before it is in).
import "#lib/node-boot.ts";
import fs from "node:fs";
import { after, before } from "node:test";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { JSDOM } from "jsdom";
import { build, createServer, type Plugin } from "vite";
import { buildClient, type ClientBuild } from "../../../../vite.client.ts";
import { isolateControlKeys } from "#lib/controls.ts";
import { LazySettingsPanel } from "../lazy.ts";
import type { SettingsPanel } from "../settings-panel.svelte.ts";

const site = fileURLToPath(new URL("../../../../", import.meta.url));
const app = new URL("../../../app/", import.meta.url);
export const icons: Record<string, string> = JSON.parse(
  fs.readFileSync(
    new URL("../../../../../shared/icons.json", import.meta.url),
    "utf8",
  ),
);
const cache = new URL(
  "../../../../node_modules/.cache/bsr-islands-test/panel/",
  import.meta.url,
);

// src/app/'s settings store, as the page uses it
interface Store {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  userValue(key: string): unknown;
  holder(key: string): string | null;
  set(key: string, value: unknown): void;
  setPage(values: Record<string, unknown>): string[];
  setMap(
    request: {
      values: Record<string, unknown>;
      sources: Record<string, string>;
    } | null,
    applied: boolean,
  ): string[];
  onChange(listener: (settings: unknown, key: string | null) => void): void;
  onLayers(listener: () => void): void;
}
interface Web {
  Settings: new () => Store;
}

export let client: ClientBuild;
// the islands' chunks (theirs and the packages')
export let bundle: string;
export let panelChunk: string;
type Islands = typeof import("../mount.ts");

export let islands: Islands;
// as a dev server serves them: compiled for development, with the HMR wrappers its markup's anchors are for
export let devIslands: Islands;
export let modules: Web;
export let dom: JSDOM;
// .tab-container's content as the server renders it: in production, and in a dev server's HMR compile
export let firstPaint: string;
export let devPaint: string;
export const scrolled: Element[] = [];

// The page's body as SvelteKit renders it (see start-page.test.ts: each mode a dependency cache of its own).
async function renderPage(mode: "production" | "development"): Promise<string> {
  const env = process.env.NODE_ENV;
  process.env.NODE_ENV = mode;
  const cacheDir = fileURLToPath(new URL(`vite-${mode}`, cache));
  const server = await createServer({
    configFile: false,
    root: site,
    cacheDir,
    logLevel: "error",
    plugins: [svelte()],
    server: { middlewareMode: true },
    appType: "custom",
  });
  try {
    const { render } = await server.ssrLoadModule("svelte/server");
    const route = await server.ssrLoadModule("/src/routes/+page.server.ts");
    const { default: page } = await server.ssrLoadModule(
      "/src/routes/+page.svelte",
    );
    return render(page, {
      props: { data: route.load ? await route.load({}) : {} },
    }).body;
  } finally {
    await server.close();
    process.env.NODE_ENV = env;
  }
}

interface ChunkFile {
  fileName: string;
  code: string;
}

// ./mount.ts as the dev server compiles it (./lazy.ts imports the source): dev and HMR, the HMR runtime a
// stand-in (a build has no import.meta.hot).
async function buildDevIslands(): Promise<ChunkFile[]> {
  const hot: Plugin = {
    name: "bsr-hot-stand-in",
    enforce: "post",
    transform: (code) =>
      code.includes("import.meta.hot")
        ? code.replaceAll("import.meta.hot", "globalThis.__bsrHot")
        : undefined,
  };
  const env = process.env.NODE_ENV;
  process.env.NODE_ENV = "development";
  try {
    const result = await build({
      configFile: false,
      root: site,
      logLevel: "error",
      mode: "development",
      plugins: [svelte({ compilerOptions: { dev: true, hmr: true } }), hot],
      resolve: { conditions: ["development", "browser"] },
      build: {
        write: false,
        minify: false,
        modulePreload: false,
        rolldownOptions: {
          input: "src/islands/panel/mount.ts",
          preserveEntrySignatures: "allow-extension",
          output: {
            entryFileNames: "islands.js",
            chunkFileNames: "islands/[name]-[hash].js",
          },
        },
      },
    });
    const outputs = Array.isArray(result)
      ? result
      : "output" in result
        ? [result]
        : [];
    return outputs
      .flatMap((o) => o.output)
      .flatMap((file) =>
        file.type === "chunk"
          ? [{ fileName: file.fileName, code: file.code }]
          : [],
      );
  } finally {
    process.env.NODE_ENV = env;
  }
}

async function importBuilt(
  files: ChunkFile[],
  dir: URL,
  entry: string,
): Promise<Islands> {
  for (const file of files) {
    const target = new URL(file.fileName, dir);
    fs.mkdirSync(new URL(".", target), { recursive: true });
    fs.writeFileSync(target, file.code);
  }
  return import(new URL(entry, dir).href);
}

const tabContainer = (html: string) =>
  new JSDOM(html).window.document.querySelector(
    "#settingsContainer .tab-container",
  )!.innerHTML;

before(async () => {
  process.env.NODE_ENV = "production";
  client = await buildClient(site, "error");
  // the lazy ones: the page's startup graph (the chrome island and Svelte's runtime with main.ts) is not theirs, nor the
  // compositor page's
  const startup = new Set(
    [...client.scripts.early, ...client.scripts.main, client.scripts.boot].map(
      (url) => url.slice(2),
    ),
  );
  bundle = client.chunks
    .filter(
      (chunk) =>
        !startup.has(chunk.fileName) &&
        chunk.facade !== "src/app/compositor.ts" &&
        chunk.modules.some(
          (id) =>
            id.startsWith("src/islands/") || id.startsWith("node_modules/"),
        ),
    )
    .map((chunk) => chunk.code)
    .join("\n");
  panelChunk = client.chunks.find(
    (chunk) => chunk.facade === "src/islands/panel/mount.ts",
  )!.code;
  const production = await renderPage("production");
  devPaint = tabContainer(await renderPage("development"));
  dom = new JSDOM(
    `<!doctype html><html><head></head><body id="body">${production}</body></html>`,
    { url: "https://replays.example/", pretendToBeVisual: true },
  );
  const window = dom.window;
  firstPaint = window.document.querySelector(
    "#settingsContainer .tab-container",
  )!.innerHTML;
  for (const name of [
    "Node",
    "Element",
    "HTMLElement",
    "HTMLInputElement",
    "HTMLSelectElement",
    "HTMLMediaElement",
    "Text",
    "Comment",
    "Event",
    "MouseEvent",
    "KeyboardEvent",
    "PointerEvent",
    "WheelEvent",
    "MutationObserver",
  ]) {
    Object.defineProperty(globalThis, name, {
      value: window[name as keyof typeof window],
      configurable: true,
      writable: true,
    });
  }
  const globals = {
    window,
    document: window.document,
    navigator: window.navigator,
    customElements: window.customElements,
    localStorage: window.localStorage,
    sessionStorage: window.sessionStorage,
    getComputedStyle: window.getComputedStyle.bind(window),
    requestAnimationFrame: window.requestAnimationFrame.bind(window),
    cancelAnimationFrame: window.cancelAnimationFrame.bind(window),
  };
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, {
      value,
      configurable: true,
      writable: true,
    });
  // jsdom lays nothing out
  window.Element.prototype.scrollIntoView = function (this: Element) {
    scrolled.push(this);
  };
  islands = await importBuilt(
    client.chunks,
    new URL("production/", cache),
    client.chunks.find(
      (chunk) => chunk.facade === "src/islands/panel/mount.ts",
    )!.fileName,
  );
  Object.defineProperty(globalThis, "__bsrHot", {
    value: { data: {}, accept() {}, acceptExports() {}, dispose() {}, on() {} },
    configurable: true,
  });
  devIslands = await importBuilt(
    await buildDevIslands(),
    new URL("development/", cache),
    "islands.js",
  );
  const appModule = async (name: string) => import(new URL(name, app).href);
  const settings = await appModule("settings/settings.ts");
  modules = { Settings: settings.Settings };
  isolateControlKeys();
});

after(() => dom?.window.close());

export const $ = (selector: string, root: ParentNode = dom.window.document) =>
  root.querySelector(selector) as HTMLElement;
export const $$ = (selector: string, root: ParentNode = dom.window.document) =>
  [...root.querySelectorAll(selector)] as HTMLElement[];
export const input = (id: string) =>
  dom.window.document.getElementById(id) as HTMLInputElement;
export const select = (id: string) =>
  dom.window.document.getElementById(id) as unknown as HTMLSelectElement;
export const rowOf = (id: string) => input(id).closest(".row") as HTMLElement;
export const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
export const host = () => $("#settingsContainer .tab-container");
// a new .tab-container with the markup (an island stays where it was hydrated)
export function freshHost(markup: string): HTMLElement {
  const next = host().cloneNode(false) as HTMLElement;
  next.innerHTML = markup;
  host().replaceWith(next);
  return next;
}
export const container = () => $("#settingsContainer");

export function fire(
  el: EventTarget,
  type: string,
  init: Record<string, unknown> = {},
) {
  const Kind = type.startsWith("pointer")
    ? dom.window.PointerEvent
    : type.startsWith("key")
      ? dom.window.KeyboardEvent
      : type === "wheel"
        ? dom.window.WheelEvent
        : type.includes("click")
          ? dom.window.MouseEvent
          : dom.window.Event;
  const event = new Kind(type, { bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(event);
  return event;
}

// What the page's scripts write into the panel at startup, before the island is in.
export function scriptWrites() {
  const document = dom.window.document;
  const text = (id: string, value: string) =>
    (document.getElementById(id)!.textContent = value);
  text("hsvActive", "Playing: Classic");
  text("hsvMessage", "Saved.");
  document.getElementById("hsvMessage")!.classList.add("error");
  const rsRoot = document.createElement("div");
  rsRoot.className = "rsRoot";
  $(
    '.settings-tab-pane[data-tab="sabers"] .subTabPane[data-sub="reesabers"]',
  ).append(rsRoot);
  document.getElementById("hsvConfigs")!.innerHTML =
    '<div id="hsvList" class="hsvList"><button class="hsvItem selected">Classic</button></div>';
  document.getElementById("hsvServer")!.innerHTML =
    '<p class="hint">Log in on BeatLeader to keep your configs in your profile.</p>';
  document.getElementById("hsvEditor")!.innerHTML =
    '<p class="hint">Loading...</p>';
  const toggle = document.createElement("div");
  toggle.id = "previewNotes";
  document.getElementById("mapViewNotesRow")!.append(toggle);
  select("randomScoreSource").disabled = true;
  document.getElementById("customHitSoundRow")!.style.display = "none";
  input("masterSettingsSlider").value = "0.5";
  ($('input[data-typed="volume"]', host()) as HTMLInputElement).value = "50";
  $('.volumeMode button[data-mixed="true"]', host()).classList.add("active");
  input("noteScale").style.setProperty("--fill", "50%");
}

interface Page {
  lazy: LazySettingsPanel;
  settings: Store;
  panel: SettingsPanel;
}

// main.ts's startup over the server's markup: the store made, the page scripts' writes; then the island
// through ./lazy.ts.
export async function startup(
  markup = firstPaint,
  {
    stored = {},
    writes = true,
  }: { stored?: Record<string, unknown>; writes?: boolean } = {},
): Promise<Page> {
  const document = dom.window.document;
  freshHost(markup);
  container().className = "panel";
  document.body.className = "";
  localStorage.setItem("settings", JSON.stringify(stored));
  const settings = new modules.Settings();
  if (writes) scriptWrites();
  const lazy = new LazySettingsPanel(
    host(),
    settings,
    icons,
    async () => islands,
  );
  await lazy.load();
  return { lazy, settings, panel: lazy.page! };
}

export let main: Page;
// the page the next tests use (an import cannot be assigned)
export function setMain(page: Page) {
  main = page;
}

export function rowOfProfile(key: string): boolean {
  return input(key).closest(".profileColor")!.classList.contains("unset");
}
