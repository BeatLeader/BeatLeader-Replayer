import assert from "node:assert/strict";
import { test } from "node:test";
import {
  BITRATE_MAX_KBPS,
  BITRATE_MIN_KBPS,
  BITRATE_STEPS,
  bitrateText,
  codecStrings,
  kbpsAt,
  positionOf,
  sizeText,
  videoBitrate,
} from "./spec.ts";

test("the bitrate slider spans its range logarithmically, snapped", () => {
  assert.equal(kbpsAt(0), BITRATE_MIN_KBPS);
  assert.equal(kbpsAt(BITRATE_STEPS), BITRATE_MAX_KBPS);
  assert.equal(kbpsAt(BITRATE_STEPS / 2), 14000);
  assert.equal(kbpsAt(100), 1700);
  assert.equal(positionOf(14929.92), 510);
  assert.equal(positionOf(500), 0);
  assert.equal(positionOf(1e6), BITRATE_STEPS);
});

test("bitrates and sizes as the tab writes them", () => {
  assert.equal(bitrateText(2500), "2.5 Mbps");
  assert.equal(bitrateText(14929.92), "15 Mbps");
  assert.equal(sizeText(14_929_920, 60), "113 MB");
  assert.equal(sizeText(1_000_000, 60), "8.9 MB");
  assert.equal(sizeText(199_065_600, 60), "1.5 GB");
});

test("Custom's bitrate, else the preset's", () => {
  assert.equal(videoBitrate(1080, 60, "high", 5000), 14_929_920);
  assert.equal(videoBitrate(1080, 60, "custom", 5000), 5_000_000);
  assert.equal(videoBitrate(1080, 60, "custom", null), 14_929_920);
  assert.equal(videoBitrate(720, 30, "standard", null), 1_935_360);
});

test("each codec names the level its size and rate need", () => {
  assert.deepEqual(codecStrings("h264", 1920, 1080, 60), [
    "avc1.64002a",
    "avc1.4d002a",
    "avc1.42e02a",
  ]);
  assert.deepEqual(codecStrings("hevc", 1920, 1080, 60), ["hvc1.1.6.L123.B0"]);
  assert.deepEqual(codecStrings("vp9", 1920, 1080, 60), ["vp09.00.41.08"]);
  assert.deepEqual(codecStrings("av1", 1920, 1080, 60), ["av01.0.09M.08"]);
  assert.deepEqual(codecStrings("hevc", 1280, 720, 30), ["hvc1.1.6.L93.B0"]);
  assert.deepEqual(codecStrings("av1", 3840, 2160, 120), ["av01.0.14M.08"]);
  assert.deepEqual(codecStrings("vp9", 3840, 2160, 120), ["vp09.00.52.08"]);
});
