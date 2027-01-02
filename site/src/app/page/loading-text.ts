// The centred loading text: what a replay still waits for before it can play, and how far along that is.
import { progressText, type Progress } from "../load/progress.ts";
import { page, type Load } from "./state.ts";

const lines = (title: string, detail: string) =>
  detail ? `${title}\n${detail}` : title;

function environmentProgress(load: Load): Progress | null {
  const loading = page.envLoading;
  const stream = loading && loading.env === load.env ? loading.stream : null;
  return stream && !stream.done
    ? { received: stream.received, total: stream.total }
    : null;
}

function songProgress(): Progress | null {
  const streamed = page.song.streamed;
  return streamed
    ? { received: streamed.received, total: streamed.total }
    : null;
}

export function loadingText(load: Load): string {
  const loader = load.loader;
  if (!load.session) {
    if (load.preview && loader.mapReady) return "Downloading song...";
    if (!load.preview && !loader.replayReady)
      return lines(
        "Downloading replay...",
        progressText(loader.replayProgress),
      );
    if (!loader.mapReady)
      return lines("Downloading map...", progressText(loader.mapProgress));
    return "Loading map...";
  }
  // the session is there before the scene and the song: a play press waits for them
  if (load.ready || load.started || load.live || page.editing) return "";
  if (load.env && !load.envDone)
    return lines(
      "Loading environment...",
      progressText(environmentProgress(load)),
    );
  if (!load.songReady)
    return lines("Loading song...", progressText(songProgress()));
  if (!load.vivifyDone) return "Loading map assets...";
  return "Loading...";
}
