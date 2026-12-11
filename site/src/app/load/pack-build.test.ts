import assert from "node:assert/strict";
import { test } from "node:test";
import { loadsAstcBuilds, packFile } from "./pack-build.ts";

test("only adapters without BC and with ASTC load the ASTC builds", () => {
  const bc = "texture-compression-bc";
  const astc = "texture-compression-astc";
  assert.equal(loadsAstcBuilds(new Set([bc, astc])), false);
  assert.equal(loadsAstcBuilds(new Set([bc])), false);
  assert.equal(loadsAstcBuilds(new Set()), false);
  assert.equal(loadsAstcBuilds(new Set([astc, "float32-filterable"])), true);
});

test("packs without an ASTC build keep their pack", () => {
  const packs = { bts: "bts.aaa.bsenv.gz", origins: "origins.bbb.bsenv.gz" };
  const astcPacks = { bts: "bts-astc.ccc.bsenv.gz" };
  assert.equal(
    packFile("bts", packs, astcPacks, true),
    "bts-astc.ccc.bsenv.gz",
  );
  assert.equal(packFile("bts", packs, astcPacks, false), "bts.aaa.bsenv.gz");
  assert.equal(
    packFile("origins", packs, astcPacks, true),
    "origins.bbb.bsenv.gz",
  );
  assert.equal(packFile("nothing", packs, astcPacks, true), undefined);
});
