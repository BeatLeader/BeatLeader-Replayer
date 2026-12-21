import type { NewMapRequest } from "#lib/new-map.ts";
import { cinemaConfig } from "../song/meta.ts";
import { songFile } from "../song/new-song.ts";
import type { VideoSong } from "../song/video.svelte.ts";
import { docs, editorWasm, type Editor } from "../wasm.ts";

export type CreationLog = Record<string, number | string | null>;

export interface Creation {
  step(stage: string, done: number | null): void;
  downloading(video: VideoSong): void;
  mark(step: string): void;
  log: CreationLog;
}

export async function createMap(
  request: NewMapRequest,
  video: VideoSong | null,
  c: Creation,
): Promise<Editor> {
  const song = request.song as File;
  let bytes: Uint8Array;
  if (video) {
    c.downloading(video);
    bytes = await video.audio;
    c.mark("download");
    Object.assign(c.log, {
      itag: video.itag,
      downloadBytes: bytes.length,
      proxyLookup: Math.round(video.times.lookup),
      sinceLink: Math.round(video.times.download),
    });
  } else bytes = new Uint8Array(await song.arrayBuffer());
  const file = await songFile(
    video ? `YouTube ${video.id}` : song.name,
    bytes,
    c.step,
  );
  c.mark("song");
  Object.assign(c.log, {
    songBytes: file.bytes.length,
    quality: file.quality,
    decode: Math.round(file.times.decode) || null,
    encode: Math.round(file.times.encode) || null,
  });
  c.step("Creating the map", null);
  const Editor = await editorWasm();
  const created = Editor.newMap(file.name, file.bytes, request.bpm ?? 120);
  const info = docs.info(created);
  if (video) {
    // the names usually came long before the audio; youtube.com may not answer here
    await Promise.race([video.named, new Promise((r) => setTimeout(r, 3000))]);
    Object.assign(info, video.songNames());
    const cover = await video.cover().catch(() => null);
    if (cover) info.coverImageFilename = created.setCover(cover);
    if (request.cinema)
      created.setFile(
        "cinema-video.json",
        new TextEncoder().encode(
          cinemaConfig({
            id: video.id,
            title: video.title,
            channel: video.channel,
            seconds: file.seconds,
          }),
        ),
      );
  } else info.songName = song.name.replace(/\.[^.]+$/, "");
  created.setInfo(JSON.stringify(info));
  return created;
}
