import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  client,
  dom,
  pages,
  playlistRoutes,
  requests,
  routes,
  settle,
  startPage,
} from "./harness.ts";

test("the playlist islands are chunks of their own, without a page module", () => {
  const startup = new Set([
    ...client.scripts.early,
    ...client.scripts.main,
    client.scripts.boot,
  ]);
  const entry = client.chunks
    .filter((chunk) => startup.has(`./${chunk.fileName}`))
    .map((chunk) => chunk.code)
    .join("\n");
  // the panel's and the picker's (./lazy.ts is in the startup graph)
  const islandChunks = client.chunks.filter(
    (chunk) =>
      !startup.has(`./${chunk.fileName}`) &&
      chunk.modules.some((id) => id.startsWith("src/islands/playlist/")),
  );
  assert.ok(
    islandChunks.every((chunk) =>
      chunk.modules.every(
        (id) => id.startsWith("src/islands/") || id.startsWith("src/lib/"),
      ),
    ),
  );
  const chunks = islandChunks.map((chunk) => chunk.code).join("\n");
  for (const text of [
    "Loading the playlist...",
    "There are no replays to watch in this playlist.",
    "Loading your playlists...",
  ]) {
    assert.ok(!entry.includes(text), text);
    assert.ok(chunks.includes(text), text);
  }
  // playlist-library.ts (and its package), ./lazy.ts, the page's "Open playlist" (main.ts), query.ts, net.ts, icons.json
  for (const text of [
    "read_bplist",
    "pkg-library",
    "/user/id",
    "Not a playlist id or link.",
    "Paste a score id or a link.",
    "credentials",
    "M7 4l13 8-13 8z",
  ])
    assert.ok(!chunks.includes(text), text);
});

for (const mode of ["production", "development"] as const) {
  test(`hydration keeps the ${mode} server markup's elements after main.ts's startup`, async () => {
    playlistRoutes();
    // the playlist's own requests never answer: the panel shows its first state
    routes.set("GET /v2/playlist/123", () => new Promise<Response>(() => {}));
    const { playlist, settings, loads } = await startPage(pages[mode], {
      playlistCollapsed: true,
      playlistPick: "top",
      playlistAutoplay: false,
    });
    const panel = $("#playlistPanel");
    const pickerHost = $("#playlistPicker");
    const elements = [
      ...panel.querySelectorAll("*"),
      ...pickerHost.querySelectorAll("*"),
    ];
    const autoplay = $("#playlistAutoplay") as HTMLInputElement;
    const pick = $("#playlistPick") as HTMLSelectElement;
    assert.equal(panel.classList.contains("collapsed"), true);
    assert.deepEqual(loads, { islands: 0, library: 0 });
    const warnings: unknown[] = [];
    const { warn, error } = console;
    console.warn = console.error = (...args: unknown[]) =>
      void warnings.push(args);
    try {
      playlist.open("123");
      assert.ok(dom.window.document.body.classList.contains("playlistOpen"));
      await playlist.loadPanel();
      await playlist.loadPicker();
      await settle();
    } finally {
      Object.assign(console, { warn, error });
    }
    assert.deepEqual(warnings, []);
    const now = [
      ...panel.querySelectorAll("*"),
      ...pickerHost.querySelectorAll("*"),
    ];
    assert.equal(now.length, elements.length);
    now.forEach((el, i) =>
      assert.ok(el === elements[i], `element ${i} <${el.tagName}> replaced`),
    );
    assert.ok($("#playlistToggle svg.icon"));
    assert.deepEqual(
      [autoplay.checked, pick.value, settings.get("playlistPick")],
      [false, "top", "top"],
    );
    assert.deepEqual(
      [
        $("#playlistToggle").title,
        $("#playlistToggle").getAttribute("aria-expanded"),
        panel.classList.contains("collapsed"),
      ],
      ["Show playlist", "false", true],
    );
    assert.equal($("#playlistStatus").textContent, "Loading the playlist...");
    // one islands and one library import per island
    assert.deepEqual(loads, { islands: 2, library: 2 });
    $("#playlistToggle").click();
    await settle();
    assert.deepEqual(
      [
        panel.classList.contains("collapsed"),
        settings.get("playlistCollapsed"),
        $("#playlistToggle").title,
      ],
      [false, false, "Hide playlist"],
    );
  });
}

test("a page without a playlist loads neither island; the calls answer as a panel without one", async () => {
  playlistRoutes();
  const { playlist, loads } = await startPage();
  playlist.onReplayUnload({ scoreId: "5" });
  playlist.matchMapItem("abc");
  assert.equal(await playlist.next(), false);
  assert.equal(await playlist.previous(), false);
  await settle();
  assert.deepEqual(
    [
      loads,
      playlist.active,
      dom.window.document.body.classList.contains("playlistOpen"),
    ],
    [{ islands: 0, library: 0 }, false, false],
  );
  // the context menu's item (the chrome asks, ui.playlistMenu): hidden until logged in with a replay
  assert.equal($("#addToPlaylist").style.display, "none");
  assert.equal(playlist.canAddReplay(), false);
  assert.deepEqual(
    requests.map((r) => r.path),
    ["/user/id"],
  );
});
