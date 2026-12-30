// The anticheat files' records (./container.ts, docs/anticheat.md).
import assert from "node:assert/strict";
import { test } from "node:test";
import { deflateRawSync } from "node:zlib";
import {
  anticheatKind,
  crc32,
  MAX_BYTES,
  readAnticheatFile,
} from "./container.ts";

const bytes = (text: string) => new TextEncoder().encode(text);
const TARF = bytes("TARF-one");

interface RecordOptions {
  codec?: number;
  length?: number;
  crc?: number;
}

function record(
  type: number,
  payload: Uint8Array,
  {
    codec = 1,
    length = payload.length,
    crc = crc32(payload),
  }: RecordOptions = {},
): Uint8Array {
  const stored = codec === 1 ? deflateRawSync(payload) : payload;
  const out = new Uint8Array(16 + stored.length);
  const view = new DataView(out.buffer);
  view.setUint8(0, type);
  view.setUint8(1, codec);
  view.setUint32(4, stored.length, true);
  view.setUint32(8, length, true);
  view.setUint32(12, crc, true);
  out.set(stored, 16);
  return out;
}

function file(magic: string, records: Uint8Array[], major = 1): Uint8Array {
  const header = new Uint8Array(8);
  header.set(bytes(magic));
  new DataView(header.buffer).setUint16(4, major, true);
  return new Uint8Array(Buffer.concat([header, ...records]));
}

const report = record(1, bytes('{"summary":"One finding."}'));

test("reads a report with its replay, packed or stored", async () => {
  for (const codec of [0, 1]) {
    const read = await readAnticheatFile(
      file("BKAC", [report, record(2, TARF, { codec })]),
    );
    assert.equal(read.kind, "report");
    assert.deepEqual(read.json, { summary: "One finding." });
    assert.deepEqual(read.recordings, [TARF]);
  }
});

test("keeps a comparison's recordings in order and skips records it doesn't know", async () => {
  const read = await readAnticheatFile(
    file("BKCM", [
      report,
      record(2, bytes("TARF-a")),
      record(9, bytes("later")),
      record(2, bytes("TARF-b")),
    ]),
  );
  assert.equal(read.kind, "comparison");
  assert.deepEqual(
    read.recordings.map((tarf) => new TextDecoder().decode(tarf)),
    ["TARF-a", "TARF-b"],
  );
});

test("a flagged cut is a TARF file itself", async () => {
  assert.equal(anticheatKind(TARF), "cut");
  assert.deepEqual(await readAnticheatFile(TARF), {
    kind: "cut",
    json: null,
    recordings: [TARF],
  });
});

test("says what is wrong with a file it can't read", async () => {
  const replay = record(2, TARF);
  const broken: [Uint8Array, RegExp][] = [
    [bytes("BSOR...."), /not a BeatKhana anticheat file/],
    [file("BKAC", [report, replay], 2), /version 2 is not supported/],
    [file("BKAC", [report, replay]).slice(0, -3), /cut off/],
    [file("BKAC", [report, record(2, TARF, { crc: 1 })]), /damaged/],
    [
      file("BKAC", [report, record(2, TARF, { length: 3 })]),
      /longer than it says/,
    ],
    [
      file("BKAC", [report, record(2, TARF, { length: 99 })]),
      /shorter than it says/,
    ],
    [
      file("BKAC", [report, record(2, TARF, { length: MAX_BYTES + 1 })]),
      /too large/,
    ],
    [file("BKAC", [report, record(2, TARF, { codec: 7 })]), /unknown way/],
    [file("BKAC", [record(1, bytes("[1]")), replay]), /not an object/],
    [file("BKAC", [replay]), /no report/],
    [file("BKAC", [report]), /no replay/],
  ];
  for (const [input, message] of broken)
    await assert.rejects(readAnticheatFile(input), message);
});
