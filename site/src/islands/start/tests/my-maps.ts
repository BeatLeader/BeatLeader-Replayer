import assert from "node:assert/strict";
import { test } from "node:test";
import {
  $,
  MAPS_URL,
  REPLAYS_URL,
  copy,
  dom,
  json,
  main,
  mount,
  requests,
  responses,
  settle,
} from "./harness.ts";

test("My maps: MapsFolder shows its list, the trending one and Random hide", async () => {
  $('.startSource [data-source="local"]').click();
  await settle();
  assert.deepEqual(main.calls.splice(0), [["mapsFolder.show"]]);
  assert.equal(localStorage.getItem("bsr.startMapSource"), "local");
  assert.deepEqual(
    [
      $("#startLocal").hidden,
      $("#startItems").hidden,
      $("#startRandom").hidden,
    ],
    [false, true, true],
  );
  assert.equal($("#startListTitle").textContent, "My maps");
  assert.equal(
    $('.startSource [data-source="local"]').getAttribute("aria-pressed"),
    "true",
  );
  $('.startSource [data-source="trending"]').click();
  await settle();
  assert.deepEqual(
    [
      $("#startLocal").hidden,
      $("#startItems").hidden,
      $("#startRandom").hidden,
    ],
    [true, false, false],
  );
});

test("Random replay and the file button", () => {
  $("#startRandom").click();
  const input = $("#startFileInput") as HTMLInputElement;
  let opened = 0;
  input.click = () => void opened++;
  $("#startFile").click();
  const file = new dom.window.File(["x"], "a.bsor");
  Object.defineProperty(input, "files", { value: [file], configurable: true });
  input.dispatchEvent(new dom.window.Event("change", { bubbles: true }));
  assert.equal(opened, 1);
  assert.deepEqual(main.calls.splice(0), [["random"], ["openFiles", [file]]]);
});

test('hide, then showLocal on Home’s "My maps"', async () => {
  main.page.hide();
  assert.equal(
    dom.window.document.body.classList.contains("startShown"),
    false,
  );
  assert.equal(
    dom.window.document.documentElement.classList.contains("startEarly"),
    false,
  );
  main.page.show();
  main.page.showLocal();
  await settle();
  assert.deepEqual(main.calls.splice(0), [["mapsFolder.show"]]);
  assert.equal($("#startListTitle").textContent, "My maps");
});

test("a list that did not load, an empty one, the session cache", async () => {
  localStorage.clear();
  sessionStorage.clear();
  const failing = mount(copy());
  responses.set(
    REPLAYS_URL,
    async () => (await settle(), new Response(null, { status: 500 })),
  );
  failing.page.show();
  await Promise.resolve();
  assert.equal($("#startItems", failing.host).textContent, "Loading…");
  assert.equal(
    $("#startItems", failing.host).getAttribute("aria-busy"),
    "true",
  );
  await settle();
  await settle();
  assert.equal(
    $("#startItems", failing.host).textContent,
    "The list did not load.",
  );

  responses.set(MAPS_URL, json({ data: [] }));
  failing.page.setTab("maps", false);
  await settle();
  assert.equal(
    $("#startItems", failing.host).textContent,
    "Nothing here right now.",
  );

  sessionStorage.setItem(
    "bsr.start.replays",
    JSON.stringify({ at: Date.now(), items: [{ id: 7, song: "Cached" }] }),
  );
  const before = requests.length;
  const cached = mount(copy());
  cached.page.show();
  await settle();
  assert.equal(requests.length, before);
  assert.equal($("#startItems .startSong", cached.host).textContent, "Cached");
});

test("without MapsFolder no source switch", () => {
  localStorage.setItem("bsr.startTab", "maps");
  const { host } = mount(copy(), { mapsFolder: false });
  assert.equal($(".startSource", host).hidden, true);
});
