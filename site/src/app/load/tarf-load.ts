// TournamentAssistant's TARF recordings, fed through the player's replay path.

import { fetchOk } from "../net/net.ts";
import type { Tarf } from "../live/tarf-shell.ts";
import type { ReplayHeadInfo, MapInfo } from "./loader-types.ts";
import type { Loader } from "./loader.ts";
import { pushZipStream, fetchZip, loadMap } from "./map-files.ts";
import { normalizeHash } from "./requests.ts";

// An explicit zip, else the embedded files, else the network map.
export async function loadTarfUrl(
  loader: Loader,
  url: string,
  mapUrl: string | null = null,
): Promise<void> {
  try {
    loader.hooks.status("TARF replay");
    if (loader.resources)
      await loadTarf(
        loader,
        null,
        null,
        mapUrl,
        await loader.resources.tarf(url),
      );
    else {
      const { downloadTarf } = await import("../live/tarf-shell.ts");
      await loadTarf(
        loader,
        await downloadTarf(
          await fetchOk(url, { signal: loader.signal }),
          loader.replayProgress,
        ),
        null,
        mapUrl,
      );
    }
  } catch (e) {
    loader.fail(`TARF replay: ${(e as Error).message || e}`);
  }
}

export async function loadTarf(
  loader: Loader,
  bytes: Uint8Array | null,
  zipFile: File | null = null,
  mapUrl: string | null = null,
  parsed: Tarf | null = null,
): Promise<void> {
  const { parseTarf } = await import("../live/tarf-shell.ts");
  const replay = parsed || parseTarf(bytes!);
  if (loader.signal.aborted) return;
  if (!replay.frames)
    throw new Error("TARF recording has no complete motion frames");
  loader.tarf = replay;
  loader.player.reset(replay.mode, replay.difficulty);
  const info: ReplayHeadInfo = JSON.parse(
    loader.player.replay_whole(replay.bsor),
  );
  loader.mapHash = normalizeHash(info.hash);
  loader.mark("replayHead");
  loader.hooks.info({
    player: info.playerName,
    song: info.songName,
    mapper: info.mapper,
    difficulty: info.difficulty,
    mode: info.mode,
    replay: info,
  });
  if (loader.hooks.recorded) loader.hooks.recorded(replay.recorded);
  loader.replayDone();
  if (zipFile || mapUrl) {
    loader.mapRequested = true;
    if (zipFile) await pushZipStream(loader, zipFile.stream(), zipFile.size);
    else await fetchZip(loader, mapUrl!, []);
  } else if (replay.mapFiles) {
    loader.mapRequested = true;
    const files = replay.mapFiles;
    const find = (name: string) =>
      [...files].find(([key]) => key.toLowerCase() === name.toLowerCase())?.[1];
    const infoBytes = [...files].find(([key]) =>
      /(^|\/)info\.dat$/i.test(key),
    )?.[1];
    if (!infoBytes) throw new Error("embedded TARF map has no Info.dat");
    const map: MapInfo = JSON.parse(loader.player.map_info(infoBytes));
    loader.setEnvironment(map.environment);
    for (const [name, data] of files) loader.player.map_file(name, data);
    loader.player.map_files_done();
    loader.mark("mapFiles");
    const song = map.songFilename && find(map.songFilename);
    if (song && loader.song) loader.hooks.song.whole(song);
    loader.mapDone();
    loader.resolveMapComplete();
  } else {
    await loadMap(loader, {
      hash: info.hash,
      mode: info.mode,
      difficulty: info.difficulty,
    });
  }
}
