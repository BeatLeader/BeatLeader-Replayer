// What the field's text names: src/app/load/query.ts parseReplayQuery / parseMapQuery's answers, and the hint for each.

export interface QueryError {
  kind?: undefined;
  error: string;
}

export type PreviewSource =
  | { key: string }
  | { hash: string }
  | { zip: string }
  | { leaderboard: string };

export type ReplayQuery =
  | { kind: "score"; scoreId: string }
  | { kind: "link"; link: string }
  | { kind: "playlist"; id: string }
  | { kind: "page"; query: string; load: { kind: string; playerID?: string } };

export type MapQuery =
  | { kind: "key"; key: string }
  | { kind: "hash"; hash: string }
  | { kind: "zip"; url: string }
  | { kind: "leaderboard"; id: string }
  | {
      kind: "page";
      query: string;
      load: {
        kind: "preview";
        source: PreviewSource;
        difficulty: string | null;
        mode: string | null;
      };
    };

export function describeReplay(query: ReplayQuery): string {
  switch (query.kind) {
    case "score":
      return `BeatLeader score ${query.scoreId} — Enter to open`;
    case "link":
      return "A replay file link — Enter to open";
    case "playlist":
      return `Playlist ${query.id} — Enter to open`;
    case "page":
      if (query.load.kind === "preview")
        return "A map preview link — Enter to open";
      if (query.load.kind === "playerScore")
        return `The replay of player ${query.load.playerID} on this map — Enter to open`;
      return "A replay player link (its time, speed and camera kept) — Enter to open";
  }
}

// the Editor tab's: the map editor opens it
export function describeEdit(query: MapQuery): string {
  switch (query.kind) {
    case "page":
      return "A map preview link — Enter to edit the map";
    case "key":
      return `BeatSaver map ${query.key} — Enter to edit`;
    case "hash":
      return "A map by its hash — Enter to edit";
    case "zip":
      return "A map zip link — Enter to edit";
    case "leaderboard":
      return `BeatLeader leaderboard ${query.id} — Enter to edit its map`;
  }
}

export function describeMap(query: MapQuery): string {
  switch (query.kind) {
    case "page":
      return "A map preview link — Enter to open";
    case "key":
      return `BeatSaver map ${query.key} — Enter to preview`;
    case "hash":
      return "A map by its hash — Enter to preview";
    case "zip":
      return "A map zip link — Enter to preview";
    case "leaderboard":
      return `BeatLeader leaderboard ${query.id} — Enter to preview`;
  }
}
