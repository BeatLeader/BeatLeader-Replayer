// The playlist islands in jsdom: +page.svelte rendered on the server as SvelteKit renders it, hydrated by the islands'
// chunks as the page's client build makes them (vite.client.ts), driven by ./lazy.ts (main.ts's playlist) over
// src/app/pkg-library and a stand-in for BeatLeader's API.
import "#lib/node-boot.ts";
import fs from "node:fs";
import { after, before } from "node:test";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { JSDOM } from "jsdom";
import { createServer } from "vite";
import { buildClient, type ClientBuild } from "../../../../vite.client.ts";
import { LazyPlaylist } from "../lazy.ts";
import type { Library } from "../library.ts";
import type { ReplaySource } from "../panel/types.ts";

type PanelIsland = typeof import("../mount.ts");
type PickerIsland = typeof import("../picker-mount.ts");

const site = fileURLToPath(new URL("../../../../", import.meta.url));
const app = new URL("../../../app/", import.meta.url);
const icons: Record<string, string> = JSON.parse(
  fs.readFileSync(
    new URL("../../../../../shared/icons.json", import.meta.url),
    "utf8",
  ),
);
const cache = new URL(
  "../../../../node_modules/.cache/bsr-islands-test/playlist/",
  import.meta.url,
);
const API = "https://api.beatleader.com";

let panelIsland: PanelIsland;
let pickerIsland: PickerIsland;
export let client: ClientBuild;
export let pages: Record<"production" | "development", string>;
export let dom: JSDOM;
export let requests: { method: string; path: string; body: unknown }[] = [];
export let routes = new Map<
  string,
  (body: unknown) => Response | Promise<Response>
>();

// The page's body as SvelteKit renders it, in production or in a dev server's HMR compile (a dependency cache and an HMR
// port of its own, apart from the start page test's, which runs beside it).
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
    server: { middlewareMode: true, hmr: { port: 24690 } },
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

export const json =
  (value: unknown, status = 200) =>
  () =>
    new Response(value === undefined ? "" : JSON.stringify(value), {
      status,
      statusText: status === 200 ? "OK" : "Error",
    });

before(async () => {
  process.env.NODE_ENV = "production";
  client = await buildClient(site, "error");
  pages = {
    production: await renderPage("production"),
    development: await renderPage("development"),
  };
  dom = new JSDOM(
    `<!doctype html><html><head></head><body id="body">${pages.production}</body></html>`,
    { url: "https://replays.example/", pretendToBeVisual: true },
  );
  const window = dom.window;
  const globals = {
    window,
    document: window.document,
    customElements: window.customElements,
    localStorage: window.localStorage,
    sessionStorage: window.sessionStorage,
    location: window.location,
    navigator: window.navigator,
    matchMedia: () => ({ matches: true }),
  };
  for (const name of [
    "Node",
    "Element",
    "HTMLElement",
    "HTMLMediaElement",
    "Text",
    "Comment",
    "Event",
    "KeyboardEvent",
    "MouseEvent",
    "MutationObserver",
  ]) {
    Object.defineProperty(globalThis, name, {
      value: window[name as keyof typeof window],
      configurable: true,
      writable: true,
    });
  }
  for (const [name, value] of Object.entries(globals))
    Object.defineProperty(globalThis, name, {
      value,
      configurable: true,
      writable: true,
    });
  Object.defineProperty(globalThis, "fetch", {
    configurable: true,
    writable: true,
    value: async (url: string, options: RequestInit = {}) => {
      const path = url.startsWith(API) ? url.slice(API.length) : url;
      const method = options.method || "GET";
      const body =
        typeof options.body === "string"
          ? JSON.parse(options.body)
          : options.body;
      requests.push({ method, path, body });
      const respond = routes.get(`${method} ${path}`);
      return respond
        ? respond(body)
        : new Response("", { status: 404, statusText: "Not Found" });
    },
  });
  // Svelte's runtime reads the DOM's prototypes as it loads
  for (const chunk of client.chunks) {
    const target = new URL(chunk.fileName, cache);
    fs.mkdirSync(new URL(".", target), { recursive: true });
    fs.writeFileSync(target, chunk.code);
  }
  const chunk = (facade: string) =>
    new URL(client.chunks.find((c) => c.facade === facade)!.fileName, cache)
      .href;
  panelIsland = await import(chunk("src/islands/playlist/mount.ts"));
  pickerIsland = await import(chunk("src/islands/playlist/picker-mount.ts"));
  // the package's wasm from its file (the page fetches it)
  const glue = await import(
    new URL("pkg-library/bsr_library_web.js", app).href
  );
  glue.initSync({
    module: fs.readFileSync(
      new URL("pkg-library/bsr_library_web_bg.wasm", app),
    ),
  });
});

after(() => dom?.window.close());

export const $ = (selector: string) =>
  dom.window.document.querySelector(selector) as HTMLElement;
export const settle = async (n = 3) => {
  for (let i = 0; i < n; i++)
    await new Promise((resolve) => setTimeout(resolve, 0));
};

// src/app/'s modules (computed specifiers: svelte-check leaves the page's scripts alone)
interface SettingsLike {
  get(key: string): unknown;
  set(key: string, value: unknown): void;
  onChange(fn: (s: unknown, key: string | null) => void): void;
}
const appModule = async <T>(name: string): Promise<T> =>
  import(new URL(name, app).href);

interface Page {
  settings: SettingsLike;
  playlist: LazyPlaylist;
  setSource(source: ReplaySource | null): void;
  calls: unknown[][];
  loads: { islands: number; library: number };
}

// main.ts's startup over a fresh page body: the store made, the playlist made; its actions as main.ts's
// (openReplay: the playlist follows the replay)
export async function startPage(
  markup = pages.production,
  stored: Record<string, unknown> = {},
): Promise<Page> {
  const document = dom.window.document;
  document.body.className = "";
  document.body.innerHTML = markup;
  localStorage.setItem("settings", JSON.stringify(stored));
  const { Settings } = await appModule<{ Settings: new () => SettingsLike }>(
    "settings/settings.ts",
  );
  const { fetchWithLogin, getApiUrl } = await appModule<{
    fetchWithLogin: unknown;
    getApiUrl: unknown;
  }>("net/net.ts");
  const settings = new Settings();
  const calls: unknown[][] = [];
  const loads = { islands: 0, library: 0 };
  let source: ReplaySource | null = null;
  const page: Page = {
    settings,
    calls,
    loads,
    playlist: null as unknown as LazyPlaylist,
    setSource: (next) => (source = next),
  };
  const actions = {
    openReplay: (next: ReplaySource, options: object) => {
      calls.push(["openReplay", next, options]);
      source = next;
      page.playlist.onReplayUnload({ ...next });
    },
    openPlaylist: (id: string) => {
      calls.push(["openPlaylist", id]);
      source = null;
      page.playlist.open(id);
    },
    source: () => source,
    finished: () => false,
    notify: (text: string, icon: string) => calls.push(["notify", text, icon]),
    prefetch: (id: string) => calls.push(["prefetch", id]),
  };
  const load = {
    panel: async () => (loads.islands++, panelIsland),
    picker: async () => (loads.islands++, pickerIsland),
    library: async () => (
      loads.library++,
      appModule<Library>("library/playlist-library.ts")
    ),
  };
  const hosts = {
    panel: $("#playlistPanel"),
    picker: $("#playlistPicker"),
    bar: {
      previous: $("#barPrevious") as HTMLButtonElement,
      next: $("#barNext") as HTMLButtonElement,
    },
  };
  page.playlist = new LazyPlaylist(
    settings,
    actions,
    { icons, fetchWithLogin, apiUrl: getApiUrl } as ConstructorParameters<
      typeof LazyPlaylist
    >[2],
    hosts,
    load,
  );
  return page;
}

export function playlistRoutes({
  logged = false,
  role = "viewer",
  vote = null as unknown,
} = {}) {
  routes = new Map();
  requests = [];
  routes.set(
    "GET /user/id",
    () => new Response(logged ? "76561198\n" : "", { status: 200 }),
  );
  routes.set(
    "GET /v2/playlist/123",
    json({
      id: 123,
      type: "replays",
      title: "Best",
      description: "Desc",
      owner: { id: "7", name: "Owner", avatar: "o.png" },
      isPublic: true,
      role,
      revision: 4,
      vote,
      items: [],
    }),
  );
  routes.set("GET /v2/playlist/123/replays", json(REPLAYS));
}

const board = (difficultyName: string, modeName = "Standard") => ({
  difficultyName,
  modeName,
  stars: 7.123,
});
const REPLAYS = [
  {
    id: 1,
    replayType: "score",
    replayId: 101,
    scoreId: 101,
    description: "Watch the walls",
    accuracy: 0.95123,
    pp: 412.5,
    player: { name: "P1", avatar: "p1.png" },
    leaderboard: {
      songName: "Song 1",
      author: "A1",
      mapper: "M1",
      coverImage: "c1.png",
      ...board("ExpertPlus"),
    },
  },
  { id: 2, replayType: "score", replayId: 102, hidden: true },
  {
    id: 3,
    replayType: "attempt",
    replayId: 103,
    replay: "https://cdn.example/103.bsortemp",
    endType: 2,
    player: { name: "P3", avatar: "" },
    leaderboard: {
      songName: "Song 3",
      author: "A3",
      mapper: "M3",
      coverImage: null,
      ...board("Hard", "Lawless"),
    },
  },
];
