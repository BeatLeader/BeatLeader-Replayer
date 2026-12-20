import fs from "node:fs";
import { after, before } from "node:test";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { JSDOM } from "jsdom";
import { createServer } from "vite";
import {
  buildClient,
  type ClientBuild,
  type ClientChunk,
} from "../../../../vite.client.ts";
import type {
  MapCard,
  MapsFolder,
} from "../../../app/library/maps-folder.svelte.ts";
import type { Shot, ShotLayer } from "../../../app/start/env-shots.ts";
import type {
  StartActions,
  StartPage,
  StartServices,
} from "../start-page.svelte.ts";
import type { TrendingRules } from "../trending.ts";
import * as engine from "../../../app/pkg/bsr_web.js";

type Islands = typeof import("../mount.ts");

// src/app/start/start-lists.ts's rules, over the engine package (started in before())
const trending: TrendingRules = {
  url: (name, apiUrl) =>
    engine.trending_url(name, apiUrl, Math.floor(Date.now() / 1000)),
  items: (name, reply) => {
    const items = engine.trending_items(name, reply);
    return items === undefined ? null : JSON.parse(items);
  },
  compact: (value) => engine.compact_count(Number(value)),
  accuracy: (accuracy) => engine.trending_accuracy(accuracy ?? 0),
  difficulties: (count) => engine.difficulties_text(count),
};

const site = fileURLToPath(new URL("../../../../", import.meta.url));
export const icons: Record<string, string> = JSON.parse(
  fs.readFileSync(
    new URL("../../../../../shared/icons.json", import.meta.url),
    "utf8",
  ),
);

export let islands: Islands;
export let built: ClientBuild;
// the islands' chunks (theirs and the packages'), all of them
export let islandChunks: ClientChunk[];
export let bundle: string;
// #startPage's content as the server renders it: in production, and in a dev server's HMR compile
export let firstPaint: string;
export let devPaint: string;
export let dom: JSDOM;
export const requests: string[] = [];
export const responses = new Map<string, () => Promise<Response>>();

// The page's body as SvelteKit renders it (the route's load, then +page.svelte). Vite takes production or development
// from NODE_ENV; a development compile has HMR, which changes the markers around components. Each mode has a dependency
// cache of its own: the optimizer builds Svelte's server runtime for one mode (its DEV flag), and the other mode's
// components would run on it.
async function renderPage(mode: "production" | "development"): Promise<string> {
  const env = process.env.NODE_ENV;
  process.env.NODE_ENV = mode;
  const cacheDir = fileURLToPath(
    new URL(
      `../../../node_modules/.cache/bsr-islands-test/vite-${mode}`,
      import.meta.url,
    ),
  );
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

before(async () => {
  engine.initSync({
    module: fs.readFileSync(
      new URL("../../../app/pkg/bsr_web_bg.wasm", import.meta.url),
    ),
  });
  process.env.NODE_ENV = "production";
  built = await buildClient(site, "error");
  // the lazy ones: the page's startup graph (the chrome island and Svelte's runtime with main.ts) is not theirs, nor the
  // compositor page's
  const startup = new Set(
    [...built.scripts.early, ...built.scripts.main, built.scripts.boot].map(
      (url) => url.slice(2),
    ),
  );
  const compositor = built.chunks.find(
    (chunk) => chunk.facade === "src/app/compositor.ts",
  )!;
  islandChunks = built.chunks.filter(
    (chunk) =>
      !startup.has(chunk.fileName) &&
      chunk !== compositor &&
      chunk.modules.some(
        (id) => id.startsWith("src/islands/") || id.startsWith("node_modules/"),
      ),
  );
  bundle = islandChunks.map((chunk) => chunk.code).join("\n");
  const production = await renderPage("production");
  devPaint = new JSDOM(
    await renderPage("development"),
  ).window.document.getElementById("startPage")!.innerHTML;
  dom = new JSDOM(
    `<!doctype html><html class="startEarly"><head></head><body id="body">${production}</body></html>`,
    { url: "https://replays.example/", pretendToBeVisual: true },
  );
  const window = dom.window;
  const globals = {
    window,
    document: window.document,
    customElements: window.customElements,
    localStorage: window.localStorage,
    sessionStorage: window.sessionStorage,
    matchMedia: () => ({ matches: true }),
  };
  for (const name of [
    "Node",
    "Element",
    "HTMLElement",
    "HTMLMediaElement",
    "Text",
    "Comment",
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
    value: async (url: string) => {
      requests.push(url);
      const respond = responses.get(
        url.replace(/date_from=\d+/, "date_from=*"),
      );
      return respond ? respond() : new Response(null, { status: 404 });
    },
  });
  firstPaint = window.document.getElementById("startPage")!.innerHTML;
  // Svelte's runtime reads the DOM's prototypes as it loads
  const out = new URL(
    "../../../../node_modules/.cache/bsr-islands-test/start/",
    import.meta.url,
  );
  for (const chunk of built.chunks) {
    const target = new URL(chunk.fileName, out);
    fs.mkdirSync(new URL(".", target), { recursive: true });
    fs.writeFileSync(target, chunk.code);
  }
  islands = await import(
    new URL(
      built.chunks.find(
        (chunk) => chunk.facade === "src/islands/start/mount.ts",
      )!.fileName,
      out,
    ).href
  );
});

after(() => dom?.window.close());

export const $ = (selector: string, root: ParentNode = dom.window.document) =>
  root.querySelector(selector) as HTMLElement;
export const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

export const REPLAYS_URL =
  "net:https://api.example/scores/all?sortBy=replaysWatched&order=desc&date_from=*&leaderboardContext=general&count=12";
export const MAPS_URL =
  "net:https://api.example/maps?leaderboardContext=general&page=1&type=all&date_from=*&date_range=score&sortBy=playcount&order=desc&count=12&allTypes=0&allRequirements=0&duration_from=40";

export const SCORES = {
  data: [
    {
      id: 101,
      accuracy: 0.95123,
      replaysWatched: 12345,
      leaderboard: {
        song: {
          name: "Song A",
          mapper: "Mapper A",
          coverImage: "https://cdn.example/a.png",
        },
        difficulty: { difficultyName: "ExpertPlus", modeName: "Lawless" },
      },
      player: { name: "Player A", avatar: "https://cdn.example/pa.png" },
    },
    {
      id: 102,
      accuracy: 0,
      replaysWatched: 7,
      leaderboard: {
        song: { name: "Song <B>" },
        difficulty: { difficultyName: "Hard", modeName: "Standard" },
      },
      player: { name: "Player B" },
    },
  ],
};
export const MAPS = {
  data: [
    {
      hash: "abc123",
      name: "Map A",
      mapper: "Mapper M",
      coverImage: null,
      difficulties: [{ plays: 1500 }, { plays: 20 }],
    },
    {
      hash: "def456",
      name: "Map B",
      mapper: "Mapper N",
      difficulties: [{ plays: 3 }],
    },
  ],
};

export function json(value: unknown) {
  return async () => new Response(JSON.stringify(value), { status: 200 });
}

interface Mounted {
  page: StartPage;
  host: HTMLElement;
  calls: unknown[][];
  shots: [ShotLayer, Shot][];
}

// My maps as main.ts makes it (maps-folder.svelte.ts): its state, `cards` listed
function folderStub(show: () => void, cards: MapCard[] = []): MapsFolder {
  const none = () => {};
  const state = {
    supported: true,
    kind: "levels",
    filter: "",
    status: "",
    where: "",
    grantShown: false,
    noteShown: false,
    cards,
    more: 0,
    input: null,
  };
  const actions = {
    show,
    setKind: none,
    setFilter: none,
    showMore: none,
    pick: none,
    pickedFiles: none,
    grant: none,
    refresh: none,
    cover: none,
    open: none,
  };
  return { ...state, ...actions } as unknown as MapsFolder;
}

// main.ts's actions, recorded, and stand-ins for src/app/'s modules
export function client({ mapsFolder = true } = {}) {
  const calls: unknown[][] = [];
  const shots: [ShotLayer, Shot][] = [];
  const record =
    (name: string) =>
    (...args: unknown[]) =>
      void calls.push([name, ...args]);
  const actions: StartActions = {
    openQuery: record("openQuery"),
    openPreview: record("openPreview"),
    openFiles: record("openFiles"),
    random: record("random"),
    editMap: record("editMap"),
    editFiles: record("editFiles"),
    newMap: record("newMap"),
    videoSong: (id) => {
      calls.push(["videoSong", id]);
      return {
        id,
        thumbnail: `thumb:${id}`,
        title: "Artist - Song (Official Video)",
        channel: "Artist",
        stage: "downloading",
        loaded: 1e6,
        total: 4e6,
        error: null,
        cancel: () => void calls.push(["cancel", id]),
      };
    },
    mapsFolder: mapsFolder ? folderStub(record("mapsFolder.show")) : null,
  };
  const services: StartServices = {
    icons,
    parseReplayQuery: (text) =>
      /^\d+$/.test(text)
        ? { kind: "score", scoreId: text }
        : { error: "Not a score id or a link." },
    parseMapQuery: (text) =>
      /^[0-9a-f]{1,8}$/i.test(text)
        ? { kind: "key", key: text }
        : { error: "Not a bsr code, a map hash or a link." },
    youtubeVideoId: (text) =>
      text.match(/^https:\/\/youtu\.be\/([\w-]{11})$/)?.[1] ?? null,
    apiUrl: () => "https://api.example",
    net: (url) => "net:" + url,
    difficultyName: (difficulty) =>
      difficulty === "ExpertPlus" ? "Expert+" : (difficulty ?? ""),
    trending,
    randomShot: async () => ({
      env: "Origins",
      large: "origins-l.webp",
      small: "origins-s.webp",
    }),
    showShot: async (layer, shot) => {
      shots.push([layer, shot]);
      Object.assign(layer, { src: shot.large, env: shot.env, shown: true });
      return true;
    },
  };
  return { actions, services, calls, shots };
}

export function mount(
  host: HTMLElement,
  options: { mapsFolder?: boolean } = {},
): Mounted {
  const { actions, services, calls, shots } = client(options);
  return {
    page: islands.mountStartPage(host, actions, services),
    host,
    calls,
    shots,
  };
}

// another #startPage with the server's markup, for a page of its own
export function copy(markup = firstPaint): HTMLElement {
  const host = dom.window.document.createElement("div");
  host.innerHTML = markup;
  dom.window.document.body.append(host);
  return host;
}

export function type(host: HTMLElement, text: string) {
  const input = $("#startInput", host) as HTMLInputElement;
  input.value = text;
  input.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
}

export let main: Mounted;
// the island the next tests use (an import cannot be assigned)
export function setMain(mounted: Mounted) {
  main = mounted;
}

export const withoutAnchors = (html: string) =>
  html.replace(/<!--[^>]*-->/g, "");

// main.ts's startup on the server's markup before the island is in: My maps made (here
// also with a folder listed, as once My maps was open), drawn once the island is in
const LISTED: MapCard = {
  key: "0 Map",
  folder: "Map",
  song: "Song",
  sub: "",
  byline: "Artist · Mapper",
  diffs: [{ name: "Expert", short: "Ex" }],
  others: 0,
  ago: "just now",
  cover: null,
  item: {} as MapCard["item"],
};

export async function startup(markup: string, listed: boolean) {
  const host = copy(markup);
  return { host, mapsFolder: folderStub(() => {}, listed ? [LISTED] : []) };
}
