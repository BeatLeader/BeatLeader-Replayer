// A map playlist's entries, one per difficulty: /scores serves them per item; the page scores a local file's and, for
// 'top' / 'all', the picked difficulties /scores did not return.
import type { Api } from "./api.ts";
import type {
  Board,
  Entry,
  Item,
  Library,
  MapBoards,
  Settings,
} from "./library.ts";

// the scores read per leaderboard for "top score without modifiers"
const LOCAL_SCORES = 10;

// a map entry's key: difficulty/mode
export function entryKey(entry: Entry): string | null {
  return entry.difficulty ? `${entry.difficulty}/${entry.mode}` : null;
}

export function isPlayable(entry: Entry | undefined): boolean {
  return !!entry && !entry.hidden && !!(entry.scoreId || entry.replay);
}

interface Client {
  api: Api;
  library: Library;
  settings: Settings;
  loginId(): Promise<string>;
}

export class MapEntries {
  readonly #client: Client;
  // a map's leaderboards per hash for the page's life (null: not on BeatLeader)
  readonly #boards = new Map<string, Promise<MapBoards | null>>();

  constructor(client: Client) {
    this.#client = client;
  }

  mode(): string {
    return this.#client.library.difficultyMode(
      this.#client.settings.get("playlistDifficulties"),
    );
  }

  mapBoards(hash: string | undefined): Promise<MapBoards | null> {
    const key = String(hash || "").toLowerCase();
    let request = this.#boards.get(key);
    if (!request) {
      request = this.#client
        .api<MapBoards>(`/leaderboards/hash/${key}`)
        .catch((error) =>
          error.status === 404 ? null : Promise.reject(error),
        );
      // a failed request is asked again next time
      request.catch(() => this.#boards.delete(key));
      this.#boards.set(key, request);
    }
    return request;
  }

  async remote(playlistId: string, batch: Item[]): Promise<Entry[]> {
    const { api, library, settings } = this.#client;
    const mode = this.mode();
    const served = await api<Entry[]>(
      library.scoresPath(
        playlistId,
        batch.map((other) => other.id),
        settings.get("playlistPick"),
        mode,
      ),
    );
    if (mode === "playlist") return served;
    const picked = batch.filter(
      (item) => item.hash && (item.difficulties || []).length,
    );
    if (!picked.length) return served;
    const playerId = await this.scorePlayer();
    const out = served.filter(
      (entry) => !picked.some((item) => item.id === entry.itemId),
    );
    await Promise.all(
      picked.map(async (item) => {
        const own = served.filter((entry) => entry.itemId === item.id);
        const data = await this.mapBoards(item.hash);
        if (!data || !(data.leaderboards || []).length) {
          out.push(...own);
          return;
        }
        for (const { board, entry } of library.boardPlan(
          data.leaderboards || [],
          [],
          mode,
          own,
        )) {
          out.push(
            entry || (await this.boardEntry(item, data, board, playerId)),
          );
        }
      }),
    );
    // the items in the playlist's order, each item's entries in their play order
    return library.entryOrder(
      batch.map((item) => item.id),
      out,
    );
  }

  async local(batch: Item[]): Promise<Entry[]> {
    const { library } = this.#client;
    const mode = this.mode();
    const playerId = await this.scorePlayer();
    const out: Entry[] = [];
    await Promise.all(
      batch.map(async (item) => {
        const data = await this.mapBoards(item.hash);
        if (!data) {
          out.push({ itemId: item.id, hidden: true });
          return;
        }
        for (const { board } of library.boardPlan(
          data.leaderboards || [],
          item.difficulties || [],
          mode,
          [],
        )) {
          out.push(await this.boardEntry(item, data, board, playerId));
        }
      }),
    );
    return out;
  }

  // "My score": the logged-in player (logged out: a 400, as the API answers /scores?pick=player); null for other picks.
  async scorePlayer(): Promise<string | null> {
    if (this.#client.settings.get("playlistPick") !== "player") return null;
    const playerId = await this.#client.loginId();
    if (!playerId)
      throw Object.assign(new Error("Not logged in"), { status: 400 });
    return playerId;
  }

  // An entry the page scores itself: `board` of the item's map (`data`: its leaderboards).
  async boardEntry(
    item: Item,
    data: MapBoards,
    board: Board,
    playerId: string | null,
  ): Promise<Entry> {
    const { api, library, settings } = this.#client;
    const difficulty = board.difficulty;
    let score: unknown;
    if (playerId) {
      score = await api<{ playerId?: string } | null>(
        `/score/general/${playerId}/${item.hash}/${difficulty.difficultyName}/${difficulty.modeName}`,
      ).then(
        (s) => (s && s.playerId ? s : null),
        () => null,
      );
    } else {
      const page = await api<{ scores?: unknown[] } | null>(
        `/leaderboard/${board.id}?page=1&count=${LOCAL_SCORES}`,
      ).catch(() => null);
      score =
        page &&
        library.pickScore(page.scores || [], settings.get("playlistPick"));
    }
    return library.boardEntry(item.id, data.song || {}, board, score);
  }
}
