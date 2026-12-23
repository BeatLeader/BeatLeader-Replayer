// The Hit scores tab and the ReeSabers sub-tabs in jsdom: the page's modules built as the page builds them (one entry
// over src/app/hud/hit-score-configs.svelte.ts, src/app/reesabers/reesabers.svelte.ts and their mounts), on the page's settings.ts and
// the wasm packages from their files, over a stand-in for BeatLeader's API.
import "#lib/node-boot.ts";
import assert from "node:assert/strict";
import fs from "node:fs";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { JSDOM } from "jsdom";
import { build, type Plugin } from "vite";

const site = fileURLToPath(new URL("../../../", import.meta.url));
const app = new URL("../../app/", import.meta.url);
const cache = new URL(
  "../../../node_modules/.cache/bsr-islands-test/editors/",
  import.meta.url,
);
const icons: Record<string, string> = JSON.parse(
  fs.readFileSync(
    new URL("../../../../shared/icons.json", import.meta.url),
    "utf8",
  ),
);
const API = "https://api.beatleader.com";

const ENTRY = `
export {initSync as initEngine} from '/src/app/pkg/bsr_web.js';
export {initSync as initHsvEdit} from '/src/app/pkg-hsvedit/bsr_hsvedit_web.js';
export {initSync as initReeSabers} from '/src/app/pkg-reesabers/bsr_reesabers_web.js';
export {Settings} from '/src/app/settings/settings.ts';
export {HitScoreConfigs} from '/src/app/hud/hit-score-configs.svelte.ts';
export {mountHitScores} from '/src/islands/hitscores/mount.ts';
export {ReeSabers} from '/src/app/reesabers/reesabers.svelte.ts';
export {mountReeSabers} from '/src/islands/reesabers/mount.ts';
export {flushSync} from 'svelte';
`;

interface Store {
  settings: Record<string, unknown>;
  get(key: string): unknown;
  set(key: string, value: unknown): void;
}
interface Configs {
  selectedId: string;
  select(id: string): void;
}
interface Ree {
  load(): Promise<void>;
  loaded: Promise<void>;
  replayPlayer(player: { id: number; name: string } | null): void;
  user: { role?: string } | null | undefined;
}
interface Built {
  initEngine(bytes: { module: Buffer }): void;
  initHsvEdit(bytes: { module: Buffer }): void;
  initReeSabers(bytes: { module: Buffer }): void;
  Settings: new () => Store;
  HitScoreConfigs: new (
    hitScores: object,
    settings: Store,
    options?: object,
  ) => Configs;
  mountHitScores(configs: Configs, icons: Record<string, string>): void;
  ReeSabers: new (player: object, settings: Store, options?: object) => Ree;
  mountReeSabers(ree: Ree, icons: Record<string, string>): void;
  flushSync(): void;
}

let dom: JSDOM;
let built: Built;
let settings: Store;
let configs: Configs;
let ree: Ree;
const errors: unknown[] = [];
const observers: ((entries: { contentRect: { width: number } }[]) => void)[] =
  [];
const requests: string[] = [];

const BODY = `
<div class="tab-content">
	<section class="settings-tab-pane tab-pane active" data-tab="hitscores">
		<p id="hsvActive" class="hint"></p><div id="hsvConfigs" class="hsvConfigs"></div>
		<p id="hsvMessage" class="hint hsvMessage" role="status"></p>
		<div id="hsvServer" class="hsvServer"></div><div id="hsvEditor" class="hsvEditor"></div>
	</section>
	<section class="settings-tab-pane tab-pane" data-tab="sabers"><div class="subTabPane" data-sub="reesabers" hidden></div></section>
	<section class="settings-tab-pane tab-pane" data-tab="notes"><div class="subTabPane" data-sub="reesabers" hidden></div></section>
</div>`;

const CARD = {
  id: 24,
  name: "Glow",
  owner: { name: "Ann" },
  parts: 1,
  coverLink: "",
  files: [
    {
      id: 240,
      name: "glow saber",
      rootType: 0,
      link: "https://cdn.assets.beatleader.com/glow.reesaber",
    },
  ],
};

// the entry and its lazy chunks (the editor, the ReeSabers panes, the packages' wrappers) as the page's build makes them
async function buildEntry(): Promise<string> {
  const entry: Plugin = {
    name: "bsr-editors-entry",
    resolveId: (id) => (id === "editors-entry" ? "\0editors-entry" : undefined),
    load: (id) => (id === "\0editors-entry" ? ENTRY : undefined),
  };
  const result = await build({
    configFile: false,
    root: site,
    logLevel: "error",
    plugins: [svelte(), entry],
    resolve: { conditions: ["browser"] },
    build: {
      write: false,
      minify: false,
      modulePreload: false,
      rolldownOptions: {
        input: "editors-entry",
        preserveEntrySignatures: "allow-extension",
        output: { entryFileNames: "editors.js" },
      },
    },
  });
  const outputs = Array.isArray(result)
    ? result
    : "output" in result
      ? [result]
      : [];
  for (const file of outputs.flatMap((o) => o.output)) {
    const target = new URL(file.fileName, cache);
    fs.mkdirSync(new URL(".", target), { recursive: true });
    fs.writeFileSync(target, file.type === "chunk" ? file.code : file.source);
  }
  return new URL("editors.js", cache).href;
}

const $ = (selector: string) =>
  dom.window.document.querySelector(selector) as HTMLElement;
const $$ = (selector: string) =>
  [...dom.window.document.querySelectorAll(selector)] as HTMLElement[];
const settle = async (n = 5) => {
  for (let i = 0; i < n; i++)
    await new Promise((resolve) => setTimeout(resolve, 0));
  built.flushSync();
};
const click = (el: Element) => (el as HTMLElement).click();
function fire(el: Element, type: string) {
  el.dispatchEvent(new dom.window.Event(type, { bubbles: true }));
}
const button = (text: string, root: ParentNode = dom.window.document) =>
  [...root.querySelectorAll("button")].find(
    (b) => b.textContent!.trim() === text,
  )!;
// a card of a list (its name beside a tag or a note)
const named = (selector: string, name: string) =>
  $$(selector).find((el) => el.firstElementChild?.textContent === name)!;
const locals = () =>
  settings.get("hitScoreConfigs") as {
    id: string;
    name: string;
    config: Record<string, unknown>;
  }[];

before(async () => {
  dom = new JSDOM(
    `<!doctype html><html><head></head><body>${BODY}</body></html>`,
    { url: "https://replays.example/", pretendToBeVisual: true },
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
    location: window.location,
    localStorage: window.localStorage,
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
  // jsdom lays nothing out and draws nothing
  class Seen {
    constructor(
      callback: (entries: { contentRect: { width: number } }[]) => void,
    ) {
      observers.push(callback);
    }
    observe() {}
    disconnect() {}
  }
  Object.defineProperty(globalThis, "ResizeObserver", {
    value: Seen,
    configurable: true,
    writable: true,
  });
  const context = new Proxy(
    {},
    { get: (_, key) => (key === "canvas" ? null : () => {}) },
  );
  window.HTMLCanvasElement.prototype.getContext = (() => context) as never;
  window.Element.prototype.scrollIntoView = () => {};
  Object.defineProperty(globalThis, "fetch", {
    configurable: true,
    writable: true,
    value: async (url: string) => {
      const path = String(url).startsWith(API)
        ? String(url).slice(API.length)
        : String(url);
      requests.push(path);
      if (path.startsWith("/reepresets?"))
        return new Response(
          JSON.stringify({ data: [CARD], metadata: { total: 1 } }),
        );
      if (path === "/player/8/reesabers")
        return new Response(
          JSON.stringify({
            setup: { version: 1, equipped: {} },
            shown: true,
            presets: [],
          }),
        );
      return new Response("", { status: 404 });
    },
  });
  built = await import(await buildEntry());
  built.initEngine({
    module: fs.readFileSync(new URL("pkg/bsr_web_bg.wasm", app)),
  });
  built.initHsvEdit({
    module: fs.readFileSync(
      new URL("pkg-hsvedit/bsr_hsvedit_web_bg.wasm", app),
    ),
  });
  built.initReeSabers({
    module: fs.readFileSync(
      new URL("pkg-reesabers/bsr_reesabers_web_bg.wasm", app),
    ),
  });
  process.on("uncaughtException", (e) => errors.push(e));
  settings = new built.Settings();
  const hitScores = {
    player: { timeline: () => "{}", hit_scores: () => new Float32Array() },
    setEntry() {},
  };
  configs = new built.HitScoreConfigs(hitScores, settings);
  built.mountHitScores(configs, icons);
  ree = new built.ReeSabers({}, settings, { params: new URLSearchParams() });
  built.mountReeSabers(ree, icons);
  await settle();
});

after(() => dom?.window.close());

test("the list, the line on what plays, the BeatLeader box", () => {
  assert.deepEqual(
    $$("#hsvList .hsvItem .hsvName").map((el) => el.textContent),
    [
      "Game default",
      "Classic",
      "HitScoreVisualizer default",
      "HitScoreVisualizer vanilla",
    ],
  );
  assert.equal($("#hsvList .hsvItem.selected .hsvName").textContent, "Classic");
  assert.equal($("#hsvActive").textContent, "Playing: Classic");
  assert.equal(
    $("#hsvServer").textContent!.trim(),
    "Log in on BeatLeader to keep your configs in your profile.",
  );
  assert.equal($("#hsvEditor").children.length, 0);
});

test("the editor loads when it shows; a built-in copied, then edited and saved", async () => {
  click(named("#hsvList .hsvItem", "HitScoreVisualizer default"));
  for (const seen of observers) seen([{ contentRect: { width: 400 } }]);
  await settle(20);
  assert.equal(
    $("#hsvEditor > p.hint").textContent,
    "HitScoreVisualizer default is built in.",
  );
  assert.equal($(".hsvProblems").className, "hsvProblems ok");
  assert.equal($$(".hsvTabs button").length, 6);
  assert.ok($$(".hsvMode").every((b) => (b as HTMLButtonElement).disabled));
  click(button("Copy to edit"));
  await settle();
  assert.equal(locals().length, 1);
  assert.equal(configs.selectedId, `local:${locals()[0].id}`);
  assert.equal(
    ($("#hsvEditor .row .hsvText") as HTMLInputElement).value,
    "HitScoreVisualizer default (copy)",
  );
  assert.equal($("#hsvMessage").textContent, "");
  // the display mode, a region's start, a split
  click($$(".hsvMode")[0]);
  await settle();
  assert.equal(locals()[0].config.displayMode, "Format");
  const start = $(".hsvRegionEdit .settingField") as HTMLInputElement;
  const regions = (locals()[0].config.judgments as unknown[]).length;
  start.value = "114";
  fire(start, "change");
  await settle();
  assert.equal(
    (locals()[0].config.judgments as { threshold: number }[])[0].threshold,
    114,
  );
  click(button("Split", $(".hsvRegionEdit")));
  await settle();
  assert.equal((locals()[0].config.judgments as unknown[]).length, regions + 1);
  // the text builder: a chip selected, its text typed, a token added
  click($(".hsvRegionEdit .hsvChip"));
  await settle();
  const field = $(
    ".hsvRegionEdit .hsvBuilder .hsvRow .hsvText",
  ) as HTMLInputElement;
  assert.ok(field, "the selection’s field");
  field.value = "Great";
  fire(field, "input");
  await settle();
  assert.ok(
    (locals()[0].config.judgments as { text: string }[])[0].text.includes(
      "Great",
    ),
  );
  assert.equal(
    $(".hsvRegionEdit .hsvBuilder .hsvRow .hsvText"),
    field,
    "typing keeps the field",
  );
  // a boundary moved with the arrow keys
  const before = JSON.stringify(locals()[0].config.judgments);
  $(".hsvHandle").dispatchEvent(
    new dom.window.KeyboardEvent("keydown", {
      key: "ArrowLeft",
      bubbles: true,
    }),
  );
  await settle();
  assert.notEqual(JSON.stringify(locals()[0].config.judgments), before);
  click(
    $$(".hsvRegionEdit .hsvAddChip").find(
      (b) => b.textContent === "total score",
    )!,
  );
  await settle();
  const text = (locals()[0].config.judgments as { text: string }[])[0].text;
  assert.ok(text.includes("%s"), text);
  // every tab renders
  for (const tab of [
    "Chains",
    "Score parts",
    "Misses",
    "Position",
    "Advanced",
    "Scores",
  ]) {
    click(button(tab, $(".hsvTabs")));
    await settle();
    assert.equal($(".hsvTabs .active").textContent, tab);
  }
  // a miss text; the scores staying at one point
  click(button("Misses", $(".hsvTabs")));
  await settle();
  click(button("Add a miss text"));
  await settle();
  assert.deepEqual(locals()[0].config.missDisplays, [
    { text: "MISS", color: [1, 0.3, 0.3, 1] },
  ]);
  click(button("Position", $(".hsvTabs")));
  await settle();
  click(named(".hsvMode", "Stay at one point"));
  await settle();
  const z = $$(".hsvSection .row.range input")[2] as HTMLInputElement;
  z.value = "6";
  fire(z, "input");
  await settle();
  assert.deepEqual(locals()[0].config.fixedPosition, { x: 0, y: 1.6, z: 6 });
  // Advanced: the JSON applied
  click(button("Advanced", $(".hsvTabs")));
  await settle();
  const raw = $(".hsvRaw") as HTMLTextAreaElement;
  assert.equal(JSON.parse(raw.value).displayMode, "Format");
  raw.value = JSON.stringify({
    ...JSON.parse(raw.value),
    displayMode: "Numeric",
  });
  click(button("Apply JSON"));
  await settle();
  assert.equal(locals()[0].config.displayMode, "Numeric");
  assert.deepEqual(errors, []);
});

test("the start dialog makes a config from a start point", async () => {
  click(button("New"));
  await settle();
  assert.equal($$(".hsvStart .hsvMode").length, 5);
  click(named(".hsvStart .hsvMode", "Blank"));
  click(button("Create"));
  await settle();
  assert.equal(locals().length, 2);
  assert.equal(locals()[1].name, "My config");
  assert.equal($("#hsvMessage").textContent, 'Created "My config" from Blank.');
  assert.equal($(".hsvStart"), null);
  // deleted with Undo
  click($$(".hsvItemRow")[1].querySelectorAll("button")[2]);
  await settle();
  assert.equal(locals().length, 1);
  click(button("Undo"));
  await settle();
  assert.equal(locals().length, 2);
  assert.deepEqual(errors, []);
});

test("ReeSabers: a sub-tab shown loads the package and the panes; a preset added from the portal", async () => {
  $('[data-tab="sabers"] .subTabPane').hidden = false;
  await ree.loaded;
  await settle(20);
  const pane = $('[data-tab="sabers"] .rsRoot');
  assert.ok(pane, "the sabers pane");
  assert.ok($('[data-tab="notes"] .rsRoot'), "the notes pane");
  assert.deepEqual(
    [
      ...pane.querySelectorAll(".rsSegmented")[0].querySelectorAll("button"),
    ].map((b) => [b.textContent, b.className]),
    [
      ["Player's", ""],
      ["Mine", "active"],
      ["None", ""],
    ],
  );
  assert.equal(
    pane.querySelector(".rsStatus")!.textContent,
    "The base game sabers show.",
  );
  click(button("Browse presets", pane));
  await settle();
  assert.ok(requests.some((r) => r.startsWith("/reepresets?")));
  assert.equal(pane.querySelector(".rsCardName")!.textContent, "Glow");
  const refusal =
    "Log in on BeatLeader with a Patreon role (Tipper or higher) to pick presets.";
  assert.equal(pane.querySelector(".rsBrowse > .hint")!.textContent, refusal);
  assert.equal(button("Both", pane).disabled, true);
  assert.equal(button("Both", pane).title, refusal);
  ree.user = { role: "Supporter" };
  await settle();
  assert.equal(pane.querySelector(".rsBrowse > .hint"), null);
  click(button("Both", pane));
  await settle();
  const setup = settings.get("reesabersSetup") as {
    equipped: Record<string, { presetId: number; fileId: number }[]>;
  };
  assert.deepEqual(
    [setup.equipped.leftSabers, setup.equipped.rightSabers].map((l) =>
      l.map((g) => [g.presetId, g.fileId]),
    ),
    [[[24, 240]], [[24, 240]]],
  );
  click(button("My setup", pane));
  await settle();
  assert.deepEqual(
    [...pane.querySelectorAll(".rsGroupName")].map((el) => el.textContent),
    ["Glow", "Glow"],
  );
  click(pane.querySelectorAll(".rsGroup button")[1]);
  await settle();
  assert.ok(
    pane.querySelector(".rsSettings .rsNumber"),
    "the group’s settings",
  );
  ree.user = { role: "" };
  await settle();
  assert.equal(
    button("Load from a file", pane).title,
    "Picking presets requires a BeatLeader Patreon role (Tipper or higher).",
  );
  ree.user = null;
  await settle();
  assert.deepEqual(errors, []);
});

test("ReeSabers: Show picks Mine while the replay's player has no setup, and the setting stays", async () => {
  const pane = $('[data-tab="sabers"] .rsRoot');
  const show = () =>
    [
      ...pane
        .querySelectorAll(".rsSegmented")[0]
        .querySelectorAll<HTMLButtonElement>("button"),
    ].map((b) => [b.textContent!.trim(), b.className, b.disabled, b.title]);
  const playerLine = () =>
    pane
      .querySelector(".rsViews")!
      .previousElementSibling!.textContent!.replace(/\s+/g, " ")
      .trim();
  assert.deepEqual(show(), [
    [
      "Player's",
      "",
      true,
      "Player's setups show on BeatLeader replays of supporters who saved one.",
    ],
    ["Mine", "active", false, ""],
    ["None", "", false, ""],
  ]);
  ree.replayPlayer({ id: 7, name: "Pl" });
  built.flushSync();
  assert.deepEqual(show()[0], ["Player's", "active", false, ""], "loading");
  await settle(20);
  assert.ok(requests.includes("/player/7/reesabers"));
  assert.deepEqual(show(), [
    ["Player's", "", true, "Pl has no saved setup."],
    ["Mine", "active", false, ""],
    ["None", "", false, ""],
  ]);
  assert.equal(playerLine(), "Pl has no saved setup.");
  assert.equal(settings.get("reesabersSource"), undefined);
  ree.replayPlayer({ id: 8, name: "One" });
  await settle(20);
  assert.deepEqual(show(), [
    ["Player's", "active", false, ""],
    ["Mine", "", false, ""],
    ["None", "", false, ""],
  ]);
  assert.equal(playerLine(), "One's setup: 0 groups (empty). Copy to mine");
  click(button("None", pane));
  await settle();
  assert.equal(settings.get("reesabersSource"), "none");
  ree.replayPlayer({ id: 7, name: "Pl" });
  await settle(20);
  assert.deepEqual(show(), [
    ["Player's", "", true, "Pl has no saved setup."],
    ["Mine", "", false, ""],
    ["None", "active", false, ""],
  ]);
  assert.equal(settings.get("reesabersSource"), "none");
  assert.deepEqual(errors, []);
});
