// env-shots.ts in node with stand-ins for the window, fetch and the image decoder.
import assert from "node:assert/strict";
import { test } from "node:test";
import type { ShotLayer } from "./env-shots.ts";

const failing = new Set<string>();
class DecodingImage {
  decoding = "";
  fetchPriority = "";
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  set src(url: string) {
    setTimeout(() => (failing.has(url) ? this.onerror : this.onload)?.(), 0);
  }
}
const view = { innerWidth: 1920, innerHeight: 1080, devicePixelRatio: 1 };
const manifest = {
  shots: {
    origins: [{ large: "origins-l.webp", small: "origins-s.webp" }],
    empty: [],
  },
};
const requests: string[] = [];
Object.assign(globalThis, {
  window: view,
  Image: DecodingImage,
  fetch: async (url: string) => (
    requests.push(url),
    new Response(JSON.stringify(manifest))
  ),
});

const { randomShot, shotFor, showShot } = await import("./env-shots.ts");

test("the manifest: one request, a random environment with pictures, a named one", async () => {
  assert.deepEqual(await randomShot(), {
    env: "origins",
    large: "origins-l.webp",
    small: "origins-s.webp",
  });
  assert.deepEqual(await shotFor("origins"), {
    env: "origins",
    large: "origins-l.webp",
    small: "origins-s.webp",
  });
  assert.equal(await shotFor("empty"), null);
  assert.deepEqual(requests, ["assets/env-shots/manifest.json"]);
});

test("a layer shows the decoded picture for the screen; the newest ask wins; a failure changes nothing", async () => {
  const origins = {
    env: "origins",
    large: "origins-l.webp",
    small: "origins-s.webp",
  };
  const other = { env: "other", large: "other-l.webp", small: "other-s.webp" };
  const layer: ShotLayer = { shown: false };
  assert.equal(await showShot(layer, origins), true);
  assert.deepEqual(layer, {
    shown: true,
    wanted: "assets/env-shots/origins-l.webp",
    src: "assets/env-shots/origins-l.webp",
    env: "origins",
  });
  layer.shown = false;
  assert.equal(await showShot(layer, origins), true);
  assert.equal(layer.shown, true);
  const replaced = showShot(layer, other);
  view.innerWidth = view.innerHeight = 800;
  const newest = showShot(layer, origins);
  assert.deepEqual([await replaced, await newest], [false, true]);
  assert.deepEqual(
    [layer.src, layer.env],
    ["assets/env-shots/origins-s.webp", "origins"],
  );
  failing.add("assets/env-shots/other-s.webp");
  assert.equal(await showShot(layer, other), false);
  assert.deepEqual(
    [layer.src, layer.env, layer.shown],
    ["assets/env-shots/origins-s.webp", "origins", true],
  );
});
