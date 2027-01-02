// A map's files into the player: a local folder, BeatLeader's folder mirror or a zip.

import {
  readMapFile,
  findInfoFilePath,
  type MapFiles,
} from "../library/custom-levels.ts";
import { fetchOk, fetchOkActive } from "../net/net.ts";
import {
  map_sources,
  beatsaver_hash_url,
  zip_fallbacks,
  load_text,
  LoadText,
  preview_map_failure,
  replay_map_failure,
} from "../pkg/bsr_web.js";
import type { Loader } from "./loader.ts";
import type { MapSources, MapInfo } from "./loader-types.ts";
import { takePrefetchedFile } from "./prefetch.ts";
import type { Progress } from "./progress.ts";
import {
  normalizeHash,
  lookupMapFolderUrl,
  mapFolderDifficultyPath,
  mirrorSongPath,
  preloadMirrorSong,
} from "./requests.ts";
import { MIRROR_SONG } from "../audio/aac-song.ts";
import { zipEntry } from "./zip-entry.ts";

const SONGS_CDN_ZIP =
  /^https:\/\/cdn\.songs\.beatleader\.(?:xyz|com)\/([^/?#]+)\.zip(?:[?#].*)?$/i;

export function officialMap(
  hash: string | null | undefined,
  zip?: string | null,
): boolean {
  const id = hash || (zip && SONGS_CDN_ZIP.exec(zip)?.[1]);
  if (!id) return false;
  const sources: MapSources = JSON.parse(map_sources(id));
  return !sources.key;
}

export async function loadMap(
  loader: Loader,
  {
    hash,
    mapFolderUrl,
    mode,
    difficulty,
    versions,
  }: {
    hash: string | null;
    mapFolderUrl?: string | null;
    mode: string;
    difficulty: string;
    versions?: string;
  },
) {
  if (loader.mapRequested) return;
  loader.mapRequested = true;
  loader.mode = mode;
  loader.difficulty = difficulty;
  const id = normalizeHash(hash);
  const sources: MapSources = JSON.parse(map_sources(String(hash)));
  const { key } = sources;
  if (loader.customLevels && key && (await tryCustomLevels(loader, id, false)))
    return;
  try {
    loader.coverZips = sources.coverZips;
    if (key) {
      const folder = !loader.mirror
        ? null
        : mapFolderUrl !== undefined
          ? mapFolderUrl
          : await lookupMapFolderUrl(key);
      if (
        folder &&
        (await fetchFolder(
          loader,
          folder,
          zip_fallbacks(key, versions ?? "null"),
        ))
      )
        return;
      const fallbacks = zip_fallbacks(
        key,
        versions ??
          (await fetchOk(beatsaver_hash_url(key), {
            signal: AbortSignal.timeout ? AbortSignal.timeout(5000) : null,
          })
            .then((r) => r.text())
            .catch(() => "null")),
      );
      await fetchZip(loader, fallbacks.shift()!, fallbacks);
    } else {
      if (
        mapFolderUrl &&
        loader.mirror &&
        (await fetchFolder(loader, mapFolderUrl, [sources.zip!]))
      )
        return;
      await fetchZip(loader, sources.zip!, []);
    }
  } catch (error) {
    if (loader.customLevels && key && !loader.signal.aborted) {
      const found = await tryCustomLevels(loader, id, true);
      if (found) return;
      if (found === false) {
        loader.fail(load_text(LoadText.NotInCustomLevels));
        return;
      }
    }
    loader.fail(
      loader.preview
        ? preview_map_failure(id, (error as Error).message || String(error))
        : replay_map_failure(String(error)),
    );
  }
}

export async function tryCustomLevels(
  loader: Loader,
  hash: string,
  requestPermission: boolean,
): Promise<boolean | null> {
  const { files, attempted } = await loader.customLevels!.find(hash, {
    requestPermission,
  });
  if (loader.signal.aborted) return true;
  if (!files) return attempted ? false : null;
  try {
    loader.hooks.status("local map");
    const info: MapInfo = JSON.parse(
      loader.player.map_info(
        (await readMapFile(files, findInfoFilePath(files)))!,
      ),
    );
    loader.mark("mapInfo");
    loader.setEnvironment(info.environment);
    await feedLocalFiles(loader, files, info);
    const song = info.songFilename
      ? await readMapFile(files, info.songFilename)
      : null;
    if (loader.signal.aborted) return true;
    if (song) loader.hooks.song.whole(song);
    loader.localMap = true;
    loader.localFiles = files;
    if (loader.holdMap) loader.held = { folder: files };
    loader.mapDone();
    loader.resolveMapComplete();
    return true;
  } catch (error) {
    console.warn("Could not load the map from the CustomLevels folder", error);
    loader.player.map_reset();
    loader.environment = null;
    return false;
  }
}

export async function feedLocalFiles(
  loader: Loader,
  files: MapFiles,
  info: MapInfo,
) {
  for (const [name] of info.files) {
    const bytes = await readMapFile(files, name);
    if (bytes) loader.player.map_file(name, bytes);
  }
  if (info.coverImageFilename) {
    const cover = await readMapFile(files, info.coverImageFilename);
    if (cover) loader.player.map_file(info.coverImageFilename, cover);
  }
  loader.player.map_files_done();
  loader.mark("mapFiles");
}

export async function fetchFolder(
  loader: Loader,
  folderUrl: string,
  zips: string[],
): Promise<boolean> {
  loader.hooks.status("map folder");
  loader.folderUrl = folderUrl;
  const requests: Record<string, Promise<ArrayBuffer>> = {};
  const request = (path: string) => {
    if (!requests[path]) {
      const prefetched = takePrefetchedFile(folderUrl + path);
      const fresh = () =>
        loader.resources
          ? loader.resources.bytes(folderUrl + path)
          : fetchOkActive(folderUrl + path, { signal: loader.signal }).then(
              (r) => r.arrayBuffer(),
            );
      requests[path] = prefetched
        ? prefetched.then((bytes) => bytes || fresh())
        : fresh();
      requests[path].catch(() => {});
    }
    return requests[path];
  };
  if (loader.mode)
    request(mapFolderDifficultyPath(loader.mode, loader.difficulty));
  const songPath = loader.whole
    ? Promise.resolve(MIRROR_SONG)
    : mirrorSongPath(folderUrl);
  if (loader.whole) request(MIRROR_SONG);
  else if (loader.song) preloadMirrorSong(folderUrl, songPath);
  let info: MapInfo;
  try {
    const infoBytes = new Uint8Array(await request("info.dat"));
    if (loader.preview && !loader.preview.chosen) {
      loader.player.map_file("Info.dat", infoBytes);
      loader.chooseFromInfo();
    }
    info = JSON.parse(loader.player.map_info(infoBytes));
    loader.mark("mapInfo");
    loader.setEnvironment(info.environment);
    if (!loader.whole) {
      songPath.then((path) => {
        if (!loader.signal.aborted)
          loader.hooks.song.url(folderUrl + path, info.songDuration);
      });
    }
    const progress: Progress = {
      received: 1,
      total: info.files.length + 1,
      files: true,
    };
    loader.mapProgress = progress;
    const parts = await Promise.all(
      info.files.map(async ([name, path]): Promise<[string, Uint8Array]> => {
        const bytes = new Uint8Array(await request(path));
        loader.player.map_file(name, bytes);
        progress.received++;
        return [name, bytes];
      }),
    );
    if (loader.holdMap)
      loader.held = {
        mirror: [["Info.dat", infoBytes], ...parts],
        folder: folderUrl,
        zips,
      };
  } catch (error) {
    if (loader.signal.aborted) return true;
    console.warn(
      "Could not load the mirrored map, falling back to the zip",
      error,
    );
    loader.player.map_reset();
    loader.environment = null;
    loader.folderUrl = null;
    return false;
  }
  loader.player.map_files_done();
  loader.mark("mapFiles");
  if (loader.whole) {
    loader.hooks.song.whole(new Uint8Array(await request(await songPath)));
  }
  loader.mapDone();
  // complete once the song's URL is handed too (after the AAC probe), else the page starts the map silently
  if (!loader.whole) await songPath;
  loader.resolveMapComplete();
  return true;
}

export async function fetchZip(
  loader: Loader,
  zipUrl: string,
  fallbacks: string[],
): Promise<void> {
  loader.hooks.status("map zip");
  let response: Response;
  try {
    response = loader.resources
      ? new Response(await loader.resources.bytes(zipUrl))
      : await fetchOkActive(zipUrl, { signal: loader.signal });
  } catch {
    if (loader.signal.aborted) return;
    if (fallbacks.length)
      return fetchZip(loader, fallbacks.shift()!, fallbacks);
    throw new Error(load_text(LoadText.MapNotFound));
  }
  loader.zipUrl = zipUrl;
  if (loader.hooks.mapSource) loader.hooks.mapSource(zipUrl);
  await pushZipStream(
    loader,
    response.body!,
    +response.headers.get("content-length")! || 0,
  );
}

export async function pushZipStream(
  loader: Loader,
  stream: ReadableStream<Uint8Array>,
  total: number,
) {
  const player = loader.player;
  let songStarted = false;
  const feedSong = () => {
    if (loader.whole) return;
    if (player.song_restart() && songStarted) loader.hooks.song.restart();
    const bytes = player.song_bytes();
    if (bytes) {
      if (!songStarted) {
        songStarted = true;
        loader.hooks.song.pushed(0);
      }
      loader.hooks.song.push(bytes);
    }
    if (songStarted && player.song_done()) loader.hooks.song.end();
  };
  const held: Uint8Array[] | null = loader.holdMap && !loader.held ? [] : null;
  const progress: Progress = { received: 0, total };
  loader.mapProgress = progress;
  const reader = stream.getReader();
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    progress.received += value.length;
    held?.push(value);
    player.map_zip_push(value);
    loader.chooseFromInfo();
    feedSong();
    loader.environmentFromZip();
    if (!loader.mapReady && player.map_ready()) {
      loader.mark("mapFiles");
      loader.mapDone();
    }
  }
  player.map_zip_end();
  loader.chooseFromInfo();
  if (loader.preview && !loader.preview.chosen)
    throw new Error(load_text(LoadText.NoZipMap));
  feedSong();
  loader.environmentFromZip();
  if (!loader.mapReady) {
    // throws when the archive lacks the played difficulty
    player.map_ready();
    loader.mark("mapFiles");
    loader.mapDone();
  }
  loader.songStreamed = songStarted;
  if (held) loader.held = { zip: new Blob(held as BlobPart[]) };
  loader.resolveMapComplete();
}

// The mirror may hold no images; BeatSaver's CDNs ignore ranges, so the zip comes whole.
export async function coverBytes(loader: Loader): Promise<Uint8Array | null> {
  const bytes = loader.player.map_cover();
  if (bytes) return bytes;
  const name = loader.player.map_cover_name();
  if (!name || !loader.folderUrl) return null;
  let fetched: Uint8Array | null = null;
  try {
    fetched = new Uint8Array(
      await (
        await fetchOk(loader.folderUrl + name, { signal: loader.signal })
      ).arrayBuffer(),
    );
  } catch {
    for (const url of loader.coverZips || []) {
      if (loader.signal.aborted) break;
      try {
        fetched = await zipEntry(
          await (await fetchOk(url, { signal: loader.signal })).arrayBuffer(),
          name,
        );
      } catch {}
      if (fetched) break;
    }
  }
  if (loader.signal.aborted) return null;
  if (!fetched) {
    console.warn("Could not load the map cover", name);
    return null;
  }
  loader.player.map_file(name, fetched);
  return fetched;
}
