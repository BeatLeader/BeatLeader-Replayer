import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import { withScripts } from "../../../lib/server/page-scripts.ts";
import { LazyStartPage } from "../lazy.ts";
import {
  $,
  MAPS,
  MAPS_URL,
  REPLAYS_URL,
  SCORES,
  built,
  client,
  copy,
  devPaint,
  dom,
  firstPaint,
  islands,
  json,
  requests,
  responses,
  settle,
  startup,
  withoutAnchors,
} from "./harness.ts";

test("the head preloads the island only where the start page shows from the first paint", () => {
  const { start } = built.scripts;
  assert.equal(
    start[0],
    `./${built.chunks.find((chunk) => chunk.facade === "src/islands/start/mount.ts")!.fileName}`,
  );
  const html = withScripts(
    fs.readFileSync(new URL("../../../app.html", import.meta.url), "utf8"),
    built.scripts,
  ).replace(/%sveltekit\.\w+%/g, "");
  const head = (search: string) => {
    const page = new JSDOM(html, {
      url: "https://replays.example/" + search,
      runScripts: "dangerously",
      beforeParse: (window) =>
        Object.assign(window, { fetch: () => new Promise(() => {}) }),
    });
    const root = page.window.document.documentElement;
    const preloads = [...root.querySelectorAll('link[rel="modulepreload"]')]
      .map((link) => link.getAttribute("href"))
      .filter((href) => start.includes(href!));
    page.window.close();
    return [root.classList.contains("startEarly"), preloads];
  };
  assert.deepEqual(head(""), [true, start]);
  for (const search of [
    "?scoreId=1",
    "?hash=abc&difficulty=Expert",
    "?playlist=12",
    "?live=player",
    "?env=Origins",
  ])
    assert.deepEqual(head(search), [false, []], search);
  // the page's startup graph holds the island only as ./lazy.ts, which imports it at its first show
  const startup = new Set([
    ...built.scripts.early,
    ...built.scripts.main,
    built.scripts.boot,
  ]);
  const startupModules = built.chunks
    .filter((chunk) => startup.has(`./${chunk.fileName}`))
    .flatMap((chunk) => chunk.modules);
  assert.deepEqual(
    startupModules.filter((id) => id.startsWith("src/islands/start/")),
    ["src/islands/start/lazy.ts"],
  );
});

test("elsewhere the island loads at the first show, the calls made meanwhile applied in order", async () => {
  const document = dom.window.document;
  document.documentElement.classList.remove("startEarly");
  document.body.classList.remove("startShown");
  localStorage.clear();
  sessionStorage.clear();
  responses.set(REPLAYS_URL, json(SCORES));
  responses.set(MAPS_URL, json(MAPS));
  const host = copy();
  const { actions, services, calls } = client();
  let loads = 0;
  const start = new LazyStartPage(
    host,
    actions,
    services,
    async () => (loads++, islands),
  );
  // every load hides it
  start.hide();
  await settle();
  assert.deepEqual([loads, start.visible, start.page], [0, false, null]);

  const before = requests.length;
  start.show();
  start.showLocal();
  assert.equal(start.visible, true);
  // the server's markup meanwhile, shown at once
  assert.ok(document.body.classList.contains("startShown"));
  assert.equal($("#startTabMaps", host).getAttribute("aria-selected"), "false");
  assert.equal(loads, 1);
  await settle();
  await settle();
  assert.ok(start.page);
  assert.equal(start.visible, true);
  assert.ok(document.body.classList.contains("startShown"));
  assert.deepEqual(
    [
      $("#startTabMaps", host).getAttribute("aria-selected"),
      $("#startLocal", host).hidden,
      $("#startListTitle", host).textContent,
    ],
    ["true", false, "My maps"],
  );
  // show's list, then showLocal's Maps tab and My maps
  assert.deepEqual(
    requests
      .slice(before)
      .map((url) => url.replace(/date_from=\d+/, "date_from=*")),
    [REPLAYS_URL, MAPS_URL],
  );
  assert.deepEqual(calls.splice(0), [["mapsFolder.show"]]);

  start.hide();
  assert.deepEqual(
    [
      start.visible,
      document.body.classList.contains("startShown"),
      document.documentElement.classList.contains("startEarly"),
    ],
    [false, false, false],
  );
  start.show();
  assert.equal(start.visible, true);
  assert.equal(loads, 1);
});

test("a show and a hide before the island is in leave it hidden", async () => {
  const document = dom.window.document;
  document.body.classList.remove("startShown");
  const { actions, services } = client();
  const start = new LazyStartPage(
    copy(),
    actions,
    services,
    async () => islands,
  );
  start.show();
  start.hide();
  assert.equal(start.visible, false);
  await settle();
  assert.ok(start.page);
  assert.deepEqual(
    [
      start.visible,
      document.body.classList.contains("startShown"),
      document.documentElement.classList.contains("startEarly"),
    ],
    [false, false, false],
  );
});

test("on the empty URL the island loads at startup", async () => {
  dom.window.document.documentElement.classList.add("startEarly");
  const { actions, services } = client();
  let loads = 0;
  const start = new LazyStartPage(
    copy(),
    actions,
    services,
    async () => (loads++, islands),
  );
  assert.deepEqual([loads, start.visible], [1, false]);
  await settle();
  assert.ok(start.page);
  assert.equal(start.visible, false);
});

test("the development markup is a dev server’s", () => {
  // a dev compile marks each {@html} with its content's hash, for its hydration check
  assert.match(
    devPaint,
    /<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><!--[0-9a-z]+-->/,
  );
  assert.doesNotMatch(firstPaint, /<!--[0-9a-z]+-->/);
});

for (const mode of ["production", "development"] as const) {
  for (const home of [false, true]) {
    for (const listed of [false, true]) {
      test(`hydration keeps the ${mode} server markup's elements after main.ts's startup${listed ? ", My maps listed" : ""}, ${home ? "at Home" : "on the empty URL"}`, async () => {
        dom.window.document.documentElement.classList.toggle(
          "startEarly",
          !home,
        );
        // the default tab and source: Svelte, not the island's own showing of My maps, is under test
        localStorage.clear();
        const { host, mapsFolder } = await startup(
          mode === "production" ? firstPaint : devPaint,
          listed,
        );
        const elements = [...host.querySelectorAll("*")];
        const local = $("#startLocal", host).innerHTML;
        const { actions, services } = client();
        const warnings: unknown[] = [];
        const { warn, error } = console;
        console.warn = console.error = (...args: unknown[]) =>
          void warnings.push(args);
        let start: LazyStartPage;
        try {
          start = new LazyStartPage(
            host,
            { ...actions, mapsFolder },
            services,
            async () => islands,
          );
          if (home) start.show();
          await settle();
          await settle();
        } finally {
          Object.assign(console, { warn, error });
        }
        assert.deepEqual(warnings, []);
        assert.ok(start.page);
        assert.deepEqual(
          elements
            .filter((el) => !host.contains(el))
            .map((el) => el.outerHTML.slice(0, 60)),
          [],
        );
        if (listed)
          assert.equal(
            $("#startLocal .localItem .startSong", host).textContent,
            "Song",
          );
        else
          assert.equal(
            withoutAnchors($("#startLocal", host).innerHTML),
            withoutAnchors(local),
          );
        start.hide();
      });
    }
  }
}
