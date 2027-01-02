// A map preview's load: no replay, the map by its source.

import {
  type DirEntry,
  collectDirectoryFiles,
  findInfoFilePath,
  readMapFile,
} from "../library/custom-levels.ts";
import { normalizeLink, net, getApiUrl } from "../net/net.ts";
import {
  leaderboard_url,
  read_leaderboard,
  beatsaver_key_url,
  read_beatsaver_key,
  beatsaver_hash_url,
  read_beatsaver_hash,
  preview_failure,
  no_folder_map,
  zip_link_failure,
} from "../pkg/bsr_web.js";
import type { Loader } from "./loader.ts";
import type {
  PreviewRequest,
  PreviewState,
  LeaderboardMap,
  Failed,
  PreviewMap,
  MapInfo,
} from "./loader-types.ts";
import { pushZipStream, loadMap, feedLocalFiles } from "./map-files.ts";
import { takePrefetchedAnswer } from "./prefetch.ts";
import type { DifficultySet } from "./query.ts";
import { levelHash, okText } from "./requests.ts";

export interface PreviewOptions {
  mode?: string | null;
  difficulty?: string | null;
  passThrough?: boolean;
  zen?: boolean;
}

export async function loadPreview(
  loader: Loader,
  source: PreviewRequest,
  {
    mode = null,
    difficulty = null,
    passThrough = false,
    zen = false,
  }: PreviewOptions = {},
): Promise<void> {
  const prev = loader.keepMap;
  if (
    prev &&
    loader.player.swap_replay(
      mode || prev.mode || "",
      difficulty || prev.difficulty || "",
    )
  ) {
    loader.preview = {
      passThrough,
      zen,
      mode: mode || prev.mode || null,
      difficulty: difficulty || prev.difficulty || null,
      chosen: null,
      sets: null,
      hash: source.hash || prev.mapHash || "",
    };
    loader.replayReady = true;
    loader.meta = prev.meta;
    try {
      loader.choose(
        (prev.preview && prev.preview.sets) ||
          JSON.parse(loader.player.map_difficulties()),
      );
    } catch (e) {
      return loader.fail(String((e as Error).message || e));
    }
    loader.hooks.info({
      ...loader.meta,
      difficulty: loader.difficulty,
      mode: loader.mode,
      preview: true,
      hash: loader.preview.hash,
    });
    loader.adoptMap(prev);
    return;
  }
  if (prev) loader.unswap();
  loader.player.reset("", "");
  const preview: PreviewState = (loader.preview = {
    passThrough,
    zen,
    mode,
    difficulty,
    chosen: null,
    sets: null,
    hash: null,
  });
  loader.replayReady = true;
  try {
    if (source.file) {
      loader.hooks.info({
        song: source.file.name.replace(/\.zip$/i, ""),
        preview: true,
      });
      loader.mapRequested = true;
      if (loader.holdMap) loader.held = { zip: source.file };
      await pushZipStream(loader, source.file.stream(), source.file.size);
      return;
    }
    if (source.zip) {
      loader.hooks.info({ song: "", preview: true });
      loader.mapRequested = true;
      await fetchPreviewZip(loader, normalizeLink(source.zip));
      return;
    }
    if (source.local) {
      loader.mapRequested = true;
      await loadLocal(loader, source.local);
      return;
    }
    let hash = source.hash || null;
    let folder: string | null | undefined;
    let sets: DifficultySet[] | null = null;
    let meta: { song?: string; mapper?: string } = {};
    let versions: string | undefined;
    if (source.leaderboard) {
      loader.hooks.status("leaderboard");
      const response = await fetch(
        net(leaderboard_url(getApiUrl(), source.leaderboard)),
        { signal: loader.signal },
      );
      const lb: LeaderboardMap | Failed = JSON.parse(
        read_leaderboard(
          source.leaderboard,
          response.status,
          await okText(response),
        ),
      );
      if ("failure" in lb) return loader.fail(lb.failure);
      hash = lb.hash;
      folder = lb.mapFolderUrl;
      meta = { song: lb.song, mapper: lb.mapper };
      if (!preview.difficulty && lb.difficulty) {
        preview.difficulty = lb.difficulty.difficulty ?? null;
        preview.mode = lb.difficulty.mode ?? null;
      }
      if (lb.sets) sets = lb.sets;
    }
    if (source.key) {
      loader.hooks.status("BeatSaver");
      const url = net(beatsaver_key_url(source.key));
      const response = await (takePrefetchedAnswer(url) ??
        fetch(url, { signal: loader.signal }));
      versions = await okText(response);
      const map: PreviewMap | Failed = JSON.parse(
        read_beatsaver_key(source.key, response.status, versions),
      );
      if ("failure" in map) return loader.fail(map.failure);
      hash = map.hash;
      sets = map.sets;
      meta = { song: map.song, mapper: map.mapper };
    } else if (hash && !sets) {
      const response = await fetch(net(beatsaver_hash_url(hash)), {
        signal: loader.signal,
      }).catch(() => null);
      const map: PreviewMap | null = JSON.parse(
        read_beatsaver_hash(hash, await okText(response)),
      );
      if (map) {
        sets = map.sets;
        meta = { song: map.song, mapper: map.mapper };
      }
    }
    if (loader.signal.aborted) return;
    preview.hash = levelHash(hash || "");
    loader.mapHash = preview.hash.toLowerCase() || null;
    loader.meta = meta;
    if (sets) loader.choose(sets);
    if (source.leaderboard && loader.hooks.previewResolved)
      loader.hooks.previewResolved({
        hash: preview.hash,
        difficulty: loader.difficulty,
        mode: loader.mode,
      });
    loader.hooks.info({
      ...meta,
      difficulty: loader.difficulty,
      mode: loader.mode,
      preview: true,
      hash: preview.hash,
    });
    await loadMap(loader, {
      hash,
      mapFolderUrl: folder,
      mode: loader.mode || "",
      difficulty: loader.difficulty || "",
      versions,
    });
  } catch (error) {
    if (!loader.signal.aborted)
      loader.fail(preview_failure((error as Error).message || String(error)));
  }
}

export async function loadLocal(
  loader: Loader,
  { dir, folder }: { dir: DirEntry; folder: string },
) {
  loader.hooks.status("local map");
  const files = await collectDirectoryFiles(dir);
  const infoPath = findInfoFilePath(files);
  const infoBytes = infoPath ? await readMapFile(files, infoPath) : null;
  if (!infoBytes) throw new Error(no_folder_map(folder));
  loader.player.map_file("Info.dat", infoBytes);
  loader.chooseFromInfo();
  const info: MapInfo = JSON.parse(loader.player.map_info(infoBytes));
  loader.mark("mapInfo");
  loader.hooks.info({
    song: info.songName || folder,
    difficulty: loader.difficulty,
    mode: loader.mode,
    preview: true,
  });
  loader.setEnvironment(info.environment);
  await feedLocalFiles(loader, files, info);
  loader.localWatch = { dir, folder, infoName: infoPath, files: info.files };
  if (!loader.keepSong) {
    const song = info.songFilename
      ? await readMapFile(files, info.songFilename)
      : null;
    if (loader.signal.aborted) return;
    if (song) loader.hooks.song.whole(song);
  }
  loader.localMap = true;
  loader.localFiles = files;
  if (loader.holdMap) loader.held = { folder: files };
  loader.mapDone();
  loader.resolveMapComplete();
}

export async function fetchPreviewZip(loader: Loader, url: string) {
  loader.hooks.status("map zip");
  let response: Response;
  try {
    response = await fetch(net(url), { signal: loader.signal });
  } catch {
    if (loader.signal.aborted) return;
    let host = url;
    try {
      host = new URL(url).host;
    } catch {}
    throw new Error(zip_link_failure(undefined, host));
  }
  if (!response.ok) throw new Error(zip_link_failure(response.status, url));
  loader.zipUrl = url;
  if (loader.hooks.mapSource) loader.hooks.mapSource(url);
  await pushZipStream(
    loader,
    response.body!,
    +response.headers.get("content-length")! || 0,
  );
}
