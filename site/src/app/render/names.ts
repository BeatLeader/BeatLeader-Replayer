// A replay's title, and the video file named after it.
import { difficultyName } from "../chrome/difficulties.ts";
import type { Load } from "../page/state.ts";

const NAME_CHARS = 120;

// "Player - Song (Expert+)"
export function titleOf(load: Load): string {
  const info = load.info || {};
  const replay = load.replayInfo || {};
  const title = [replay.playerName || info.player, info.song]
    .map((part) => (part || "").trim())
    .filter(Boolean)
    .join(" - ");
  const difficulty = difficultyName(
    replay.difficulty || info.difficulty || load.session?.difficulty,
  );
  return (title || "Replay") + (difficulty ? ` (${difficulty})` : "");
}

// as crates/bsr-app's file_name
export function fileName(title: string): string {
  const cleaned = [...title]
    .map((c) =>
      /[<>:"/\\|?*]/.test(c)
        ? "_"
        : /[\u0000-\u001f\u007f-\u009f]/.test(c)
          ? " "
          : c,
    )
    .slice(0, NAME_CHARS)
    .join("")
    .trim()
    .replace(/[. ]+$/, "");
  return cleaned || "Replay";
}

async function exists(
  folder: FileSystemDirectoryHandle,
  name: string,
): Promise<boolean> {
  try {
    await folder.getFileHandle(name);
    return true;
  } catch {
    return false;
  }
}

// `<name>.mp4`, numbered past the folder's files
export async function freeName(
  folder: FileSystemDirectoryHandle | null,
  name: string,
): Promise<string> {
  for (let n = 1; ; n++) {
    const file = n === 1 ? `${name}.mp4` : `${name} (${n}).mp4`;
    if (!folder || !(await exists(folder, file))) return file;
  }
}
