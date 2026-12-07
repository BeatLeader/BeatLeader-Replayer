// A playlist item as its row shows it: a replay item, or a map item with a chip per difficulty.
import { entryKey, isPlayable } from "../entries.ts";
import type { Entry, Item, Library } from "../library.ts";
import type { BadgeView, RowView, ScoreView } from "./types.ts";

const END_TYPES: Record<number, string> = {
  1: "Clear",
  2: "Fail",
  3: "Restart",
  4: "Quit",
  5: "Practice",
};

interface RowContext {
  library: Library;
  mapPlaylist: boolean;
  editable: boolean;
  currentId: number | null;
  currentEntry: string | null;
}

function scoreView(entry: Entry): ScoreView {
  return {
    // a .bsorlist's own items have no avatar
    player: entry.player
      ? {
          name: entry.player.name as string,
          avatar: entry.fromFile ? null : entry.player.avatar || "",
        }
      : null,
    endType:
      entry.replayType === "attempt"
        ? END_TYPES[entry.endType as number] || "Attempt"
        : null,
    accuracy: entry.accuracy ? (entry.accuracy * 100).toFixed(2) + "%" : null,
    pp: entry.pp ? entry.pp.toFixed(2) + "pp" : null,
  };
}

function badge(
  library: Library,
  difficulty: string | undefined,
  mode: string | null | undefined,
): BadgeView {
  const [text, color] = library.difficultyBadge(difficulty, mode);
  return { text, color: color ?? undefined };
}

export function rowView(
  item: Item,
  index: number,
  { library, mapPlaylist, editable, currentId, currentEntry }: RowContext,
): RowView {
  const row: RowView = {
    id: item.id,
    number: index + 1,
    editable,
    unavailable: false,
    title: undefined,
    cover: null,
    coverIcon: "music",
    song: "",
    map: null,
    score: null,
    reason: null,
    note: item.description || null,
  };
  if (mapPlaylist) {
    const entries = item.entries;
    const isCurrent = item.id === currentId;
    const shown =
      entries &&
      (entries.find((entry) => isCurrent && entryKey(entry) === currentEntry) ||
        entries.find(isPlayable));
    const leaderboard = (
      shown ||
      (entries || []).find((entry) => entry.leaderboard) || {
        leaderboard: undefined,
      }
    ).leaderboard;
    row.cover = leaderboard
      ? leaderboard.coverImage
      : item.hash && `https://cdn.beatsaver.com/${item.hash.toLowerCase()}.jpg`;
    row.song =
      item.songName ||
      (leaderboard && leaderboard.songName) ||
      item.hash ||
      item.key ||
      "";
    const badges: BadgeView[] = entries
      ? entries
          .filter((entry) => entry.difficulty)
          .map((entry) => ({
            ...badge(library, entry.difficulty || "?", entry.mode),
            entry: entryKey(entry) as string,
            empty: !isPlayable(entry),
            current: isCurrent && entryKey(entry) === currentEntry,
            title: isPlayable(entry)
              ? "Watch this difficulty"
              : "No score to watch",
          }))
      : (item.difficulties || []).map((difficulty) =>
          badge(
            library,
            difficulty.name.charAt(0).toUpperCase() + difficulty.name.slice(1),
            difficulty.characteristic || undefined,
          ),
        );
    row.map = {
      badges,
      stars: null,
      mapper: item.levelAuthorName || (leaderboard && leaderboard.mapper) || "",
    };
    if (shown) {
      row.score = scoreView(shown);
    } else if (entries) {
      row.unavailable = true;
      row.reason = entries.some((entry) => !entry.hidden)
        ? "No score to watch"
        : "This map is not on BeatLeader";
    }
  } else if (item.hidden) {
    row.unavailable = true;
    row.coverIcon = "eye-slash";
    row.song = "This replay is private or was deleted";
  } else {
    const leaderboard = item.leaderboard || {};
    row.cover = leaderboard.coverImage;
    // a .bsorlist's own items have no song author
    row.title = item.fromFile
      ? `${leaderboard.songName}, mapped by ${leaderboard.mapper}`
      : `${leaderboard.songName} by ${leaderboard.author}, mapped by ${leaderboard.mapper}`;
    row.song = leaderboard.songName ?? "";
    row.map = {
      badges: [
        badge(library, leaderboard.difficultyName, leaderboard.modeName),
      ],
      stars: leaderboard.stars ? `★${leaderboard.stars.toFixed(2)}` : null,
      mapper: leaderboard.mapper ?? "",
    };
    row.score = scoreView(item);
  }
  return row;
}
