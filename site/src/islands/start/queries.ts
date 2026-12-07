// What the field's text names: src/app/query.ts parseReplayQuery / parseMapQuery's answers, and the hint for each.

export interface QueryError {
	kind?: undefined;
	error: string;
}

export type PreviewSource = {key: string} | {hash: string} | {zip: string} | {leaderboard: string};

export type ReplayQuery =
	| {kind: 'score'; scoreId: string}
	| {kind: 'link'; link: string}
	| {kind: 'playlist'; id: string}
	| {kind: 'page'; query: string; load: {kind: string; playerID?: string}};

export type MapQuery =
	| {kind: 'key'; key: string}
	| {kind: 'hash'; hash: string}
	| {kind: 'zip'; url: string}
	| {kind: 'leaderboard'; id: string}
	| {kind: 'page'; query: string; load: {kind: 'preview'; source: PreviewSource; difficulty: string | null; mode: string | null}};

export function describeReplay(q: ReplayQuery): string {
	switch (q.kind) {
		case 'score':
			return `BeatLeader score ${q.scoreId} — Enter to open`;
		case 'link':
			return 'A replay file link — Enter to open';
		case 'playlist':
			return `Playlist ${q.id} — Enter to open`;
		case 'page':
			if (q.load.kind === 'preview') return 'A map preview link — Enter to open';
			if (q.load.kind === 'playerScore') return `The replay of player ${q.load.playerID} on this map — Enter to open`;
			return 'A replay player link (its time, speed and camera kept) — Enter to open';
	}
}

export function describeMap(q: MapQuery): string {
	switch (q.kind) {
		case 'page':
			return 'A map preview link — Enter to open';
		case 'key':
			return `BeatSaver map ${q.key} — Enter to preview`;
		case 'hash':
			return 'A map by its hash — Enter to preview';
		case 'zip':
			return 'A map zip link — Enter to preview';
		case 'leaderboard':
			return `BeatLeader leaderboard ${q.id} — Enter to preview`;
	}
}
