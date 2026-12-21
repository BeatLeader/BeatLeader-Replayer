import assert from "node:assert/strict";
import test from "node:test";
import { folderName, freeName, writeOrder } from "./autosave.svelte.ts";

test("a WIP folder's name: the song's, safe on Windows", () => {
  assert.equal(folderName("Song: Part 1/2?"), "Song Part 1 2");
  assert.equal(folderName("  Trailing dots... "), "Trailing dots");
  assert.equal(folderName(""), "New map");
  assert.equal(folderName(undefined), "New map");
  assert.equal(folderName("a".repeat(80)).length, 60);
});

test("a free name: a number after a taken one, case ignored", () => {
  assert.equal(freeName(new Set(), "Song"), "Song");
  assert.equal(freeName(new Set(["song"]), "Song"), "Song (2)");
  assert.equal(freeName(new Set(["song", "song (2)"]), "Song"), "Song (3)");
});

test("Info.dat is written last", () => {
  const b = new Uint8Array();
  const names = writeOrder([
    ["Info.dat", b],
    ["song.ogg", b],
    ["ExpertStandard.dat", b],
  ]).map(([n]) => n);
  assert.deepEqual(names, ["song.ogg", "ExpertStandard.dat", "Info.dat"]);
});
