import assert from "node:assert/strict";
import { test } from "node:test";
import { LazySettingsPanel } from "../lazy.ts";
import {
  $,
  $$,
  dom,
  firstPaint,
  freshHost,
  host,
  icons,
  islands,
  modules,
  setMain,
  settle,
} from "./harness.ts";

test("./lazy.ts: calls before the island is in apply in order, the states as they last were", async () => {
  freshHost(firstPaint);
  localStorage.setItem("settings", JSON.stringify({}));
  const settings = new modules.Settings();
  let loads = 0;
  const lazy = new LazySettingsPanel(
    host(),
    settings,
    icons,
    async () => (loads++, islands),
  );
  lazy.showLoadTab("mapview", true);
  lazy.showTab("mapview");
  lazy.showLoadTab("mapview", false);
  lazy.showTab("camera");
  lazy.setZen(true);
  lazy.setZen(false);
  lazy.autoSubTab("notes", "custom");
  lazy.setShown("EyeTracking", true);
  assert.deepEqual([loads, lazy.page], [0, null]);
  // the server's markup meanwhile
  assert.ok(
    $('.settings-tab-button[data-tab="player"]').classList.contains("active"),
  );
  await Promise.all([lazy.load(), lazy.load()]);
  assert.equal(loads, 1);
  await settle();
  assert.ok(
    $('.settings-tab-button[data-tab="camera"]').classList.contains("active"),
  );
  assert.equal($('.settings-tab-button[data-tab="mapview"]').hidden, true);
  assert.deepEqual(
    $$(".mapViewZenOnly").map((el) => el.hidden),
    [true, true],
  );
  assert.equal(
    $('.settings-tab-pane[data-tab="notes"] [data-sub="custom"]').getAttribute(
      "aria-selected",
    ),
    "true",
  );
  assert.equal(
    (dom.window.document.getElementById("EyeTracking") as HTMLElement).style
      .display,
    "",
  );
  setMain({ lazy, settings, panel: lazy.page! });
});
