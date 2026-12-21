import assert from "node:assert/strict";
import test from "node:test";
import { jpgOrPng } from "./cover.ts";

test("JPG and PNG covers stay as they are", async () => {
  for (const head of [
    [0xff, 0xd8, 0xff, 0xe0],
    [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
  ]) {
    const bytes = new Uint8Array([...head, 1, 2, 3]);
    const got = await jpgOrPng(new Blob([bytes]));
    assert.equal(got.converted, false);
    assert.deepEqual(got.bytes, bytes);
  }
});

test("a file that is not an image is refused", async () => {
  await assert.rejects(
    jpgOrPng(new Blob([new TextEncoder().encode("not an image")])),
    /not an image/,
  );
});
