import assert from "node:assert/strict";
import test from "node:test";
import { cinemaConfig, isOggVorbis, songNames } from "./meta.ts";
import { beatsBpm, octaveOf, tempoAdvice } from "./tempo.ts";
import { proxyText } from "../../app/cinema/proxy-text.ts";

// an Ogg page header (27 bytes), its segment table, then the packet
function oggPage(segments: number[], packet: string): Uint8Array {
  const head = new Uint8Array(27);
  head.set([0x4f, 0x67, 0x67, 0x53]);
  head[26] = segments.length;
  return new Uint8Array([
    ...head,
    ...segments,
    ...new TextEncoder().encode(packet),
  ]);
}

test("Ogg Vorbis is told from Ogg Opus and the rest", () => {
  assert.equal(isOggVorbis(oggPage([30], "\x01vorbis\0\0\0\0")), true);
  assert.equal(isOggVorbis(oggPage([19], "OpusHead\x01\x02")), false);
  assert.equal(isOggVorbis(new TextEncoder().encode("ID3\x04 mp3")), false);
  assert.equal(isOggVorbis(oggPage([30], "\x01vor")), false);
  assert.equal(isOggVorbis(new Uint8Array(0)), false);
});

test("song names from video titles", () => {
  assert.deepEqual(
    songNames(
      "Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)",
      "Rick Astley",
    ),
    { songName: "Never Gonna Give You Up", songAuthorName: "Rick Astley" },
  );
  assert.deepEqual(songNames("Lift Off", "Far Out - Topic"), {
    songName: "Lift Off",
    songAuthorName: "Far Out",
  });
  assert.deepEqual(
    songNames("Song Title [Official Lyric Video]", "ArtistVEVO"),
    {
      songName: "Song Title",
      songAuthorName: "Artist",
    },
  );
  assert.deepEqual(songNames("Artist – Song (Remastered 2009)", null), {
    songName: "Song (Remastered 2009)",
    songAuthorName: "Artist",
  });
});

test("cinema-video.json as the mod writes it", () => {
  assert.equal(
    cinemaConfig({
      id: "dQw4w9WgXcQ",
      title: "A video",
      channel: "A channel",
      seconds: 212.6,
    }),
    '{\n  "videoID": "dQw4w9WgXcQ",\n  "title": "A video",\n  "author": "A channel",\n  "duration": 213,\n  "offset": 0,\n  "configByMapper": true\n}',
  );
  assert.deepEqual(
    Object.keys(
      JSON.parse(
        cinemaConfig({ id: "x", title: null, channel: null, seconds: 1 }),
      ),
    ),
    ["videoID", "duration", "offset", "configByMapper"],
  );
});

test("the proxy's errors read as YouTube's", () => {
  assert.equal(
    proxyText(
      "ERROR: [youtube] aaaaaaaaaaa: Video unavailable. This video is not available",
      404,
    ),
    "Video unavailable. This video is not available",
  );
  assert.equal(proxyText("Format not found", 404), "Format not found");
  assert.equal(proxyText("", 502), "HTTP 502");
});

function beats(bpm: number, first: number, seconds = 60): Float32Array {
  const out: number[] = [];
  for (let t = first; t < seconds; t += 60 / bpm) out.push(t);
  return new Float32Array(out);
}

test("the beats' tempo and its octave", () => {
  assert.ok(Math.abs(beatsBpm(beats(113, 0.4))! - 113) < 0.5);
  assert.equal(beatsBpm(new Float32Array([0, 0.5, 1])), null);
  assert.equal(octaveOf(226, 113), 2);
  assert.equal(octaveOf(113, 226), 0.5);
  assert.equal(octaveOf(170, 113), null);
});

test("the guess's tempo stays, moved onto the beats", () => {
  const sure = { confidence: 0.9, alternatives: [] as [number, number][] };
  const half = tempoAdvice(beats(56.5, 1), { bpm: 113, firstBeat: 1 }, sure)!;
  assert.deepEqual([half.bpm, half.shift], [113, 0]);
  assert.ok(Math.abs(half.heard - 56.5) < 0.5);
  const period = 60 / 120;
  assert.equal(
    tempoAdvice(beats(120, 1 + period / 2), { bpm: 120, firstBeat: 1 }, sure)!
      .shift,
    0.5,
  );
  assert.equal(
    tempoAdvice(beats(120, 1 + period / 4), { bpm: 120, firstBeat: 1 }, sure)!
      .shift,
    0.25,
  );
  assert.equal(
    tempoAdvice(beats(120, 1 - period / 4), { bpm: 120, firstBeat: 1 }, sure)!
      .shift,
    -0.25,
  );
  assert.equal(
    tempoAdvice(beats(120, 1.01), { bpm: 120, firstBeat: 1 }, sure)!.shift,
    0,
  );
});

test("an unsure guess takes the alternative the beats name", () => {
  const unsure = {
    confidence: 0.5,
    alternatives: [
      [270, 0.2],
      [120, 0.1],
    ] as [number, number][],
  };
  assert.equal(
    tempoAdvice(beats(120, 1), { bpm: 180, firstBeat: 1 }, unsure)!.bpm,
    120,
  );
  assert.equal(
    tempoAdvice(
      beats(120, 1),
      { bpm: 180, firstBeat: 1 },
      { ...unsure, confidence: 0.9 },
    )!.bpm,
    180,
  );
  assert.deepEqual(
    tempoAdvice(beats(100, 1), { bpm: 180, firstBeat: 1 }, unsure)!.bpm,
    180,
  );
});
