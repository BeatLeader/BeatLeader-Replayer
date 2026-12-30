import assert from "node:assert/strict";
import { test } from "node:test";
import { JSDOM } from "jsdom";
import { LazySettingsPanel } from "../lazy.ts";
import {
  $,
  $$,
  bundle,
  client,
  devIslands,
  devPaint,
  dom,
  firstPaint,
  freshHost,
  host,
  icons,
  input,
  islands,
  modules,
  panelChunk,
  scriptWrites,
  select,
} from "./harness.ts";

test("the islands’ chunks hold no page module", () => {
  // settings.ts, lib/SelectMenu.svelte, query.ts, viewer.ts, colors.ts, map-settings.ts texts
  for (const text of [
    "web-replays-settings.json",
    "Settings imported successfully",
    "selectMenuOption",
    "Paste a score id or a link.",
    "assets/models/quest.obj",
    "assets/color-schemes.json",
    "Set by this map's settings request",
  ])
    assert.ok(!bundle.includes(text), text);
  // the panel is a chunk of its own on Svelte's runtime chunk, apart from the start page's
  const panel = client.chunks.find((chunk) => chunk.code === panelChunk)!;
  const runtime = client.chunks.find(
    (chunk) =>
      chunk.modules.every((id) => id.startsWith("node_modules/")) &&
      chunk.modules.some((id) => id.startsWith("node_modules/svelte/")),
  )!;
  assert.ok(panel.imports.includes(runtime.fileName));
  assert.deepEqual(
    panel.modules.filter(
      (id) =>
        !id.startsWith("src/islands/panel/") &&
        id !== "../shared/settings-panel.json",
    ),
    [],
  );
  assert.ok(
    !client.chunks
      .find((chunk) => chunk.facade === "src/islands/start/mount.ts")!
      .code.includes("settings-tab-pane"),
  );
});

test("the server markup is the island’s, whole in .tab-container; the dev markup a dev server’s", () => {
  const paint = new JSDOM(`<div>${firstPaint}</div>`).window.document;
  assert.deepEqual(
    [...paint.body.firstElementChild!.children].map((el) => el.className),
    ["tab-buttons", "tab-content"],
  );
  assert.equal(paint.querySelectorAll(".settings-tab-pane").length, 17);
  assert.match(
    devPaint,
    /<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><!--[0-9a-z]+-->/,
  );
  assert.doesNotMatch(firstPaint, /<!--[0-9a-z]+-->/);
  // no reset buttons, labels, values or toast before the island is in
  assert.equal(
    paint.querySelector(
      ".rowReset, .sectionReset, .panelToast, [aria-labelledby]",
    ),
    null,
  );
});

for (const mode of ["production", "development"] as const) {
  test(`hydration keeps the ${mode} markup's elements and what the page's scripts wrote`, async () => {
    const document = dom.window.document;
    freshHost(mode === "production" ? firstPaint : devPaint);
    localStorage.setItem("settings", JSON.stringify({}));
    scriptWrites();
    const elements = $$("*", host());
    const snapshot = () => ({
      texts: [
        "hsvActive",
        "hsvMessage",
        "hsvConfigs",
        "hsvServer",
        "hsvEditor",
      ].map((id) => document.getElementById(id)!.innerHTML),
      attributes: ["hsvMessage", "customHitSoundRow"].map((id) =>
        document.getElementById(id)!.outerHTML.replace(/>[\s\S]*$/, ">"),
      ),
      values: ["masterSettingsSlider"].map((id) => input(id).value),
      disabled: [select("randomScoreSource").disabled],
      fill: input("noteScale").style.getPropertyValue("--fill"),
      appended: [
        $$(".rsRoot", host()).length,
        $$("#previewNotes", host()).length,
      ],
      volume: [
        ($('input[data-typed="volume"]', host()) as HTMLInputElement).value,
        $('.volumeMode button[data-mixed="true"]', host()).className,
      ],
      icons: $$(".settings-tab-button > svg.icon", host()).length,
    });
    const written = snapshot();
    const settings = new modules.Settings();
    const lazy = new LazySettingsPanel(host(), settings, icons, async () =>
      mode === "production" ? islands : devIslands,
    );
    const warnings: unknown[] = [];
    const { warn, error } = console;
    console.warn = console.error = (...args: unknown[]) =>
      void warnings.push(args);
    try {
      await lazy.load();
    } finally {
      Object.assign(console, { warn, error });
    }
    assert.deepEqual(warnings, []);
    const now = $$("*", host());
    assert.deepEqual(
      elements
        .filter((el) => !host().contains(el))
        .map((el) => el.outerHTML.slice(0, 60)),
      [],
    );
    assert.ok(now.length > elements.length);
    assert.deepEqual(snapshot(), written);
    assert.equal(written.icons, 17);
  });
}
