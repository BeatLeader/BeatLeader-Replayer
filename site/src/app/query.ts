// What the start page's fields and the page's URL name: crates/bsr-shell-core's query through the boot package
// (./boot-pkg.ts). Values cross as JSON.
import type {MapQuery, QueryError, ReplayQuery} from '../islands/start/queries.ts';
import * as boot from './boot-pkg.ts';

const TABLES: {objectKinds: [string, string, number][]; zenWalls: Record<string, number>; difficulties: string[]} = JSON.parse(boot.query_tables());

export const DIFFICULTIES: string[] = TABLES.difficulties;

// The object switches: [?hide= name, settings key, Player.set_hidden_objects bit]. `walls`: the walls in the grid;
// `decor`: the decorative ones (fake, Noodle-uninteractable or wholly outside the 4-lane grid).
export const OBJECT_KINDS: [string, string, number][] = TABLES.objectKinds;
// The walls a Zen preview keeps (Player.start_preview_zen's codes): none (the game's Zen), the decorative ones, all
// (Chroma's Force Zen Mode Walls).
export const ZEN_WALLS: Record<string, number> = TABLES.zenWalls;

export interface UrlView {
	zen: boolean;
	zenWalls: string | null;
	hide: string[];
	hud: boolean | null;
	stream: boolean;
}

// What a URL asks of the view beside its load:
//   ?zen=1                     the map preview's Zen Mode (the game's modifier: no notes, bombs, chains, arcs, walls)
//   ?zenWalls=none|decor|all   the walls Zen Mode keeps: none (the game's), the decorative ones, all (Chroma's Force Zen
//                              Mode Walls)
//   ?hide=notes,walls,...      object kinds not drawn (OBJECT_KINDS' names, comma-separated; `walls` the walls in the
//                              grid, `decor` the decorative ones; `all`: every kind); unknown names are left out
//   ?hud=0 / ?hud=1            the HUD off / on (the HUD setting, for this page)
//   ?stream=1                  a browser source with no input (a stream's): it plays without a click and loops, no bar,
//                              cursor, Home, notices, side views, skip-intro button or picker opening by itself
export function viewOf(params: URLSearchParams): UrlView {
	return JSON.parse(boot.view_of(params.toString()));
}

// The settings' page layer (values for the page's life, never saved) for a view.
export function viewPage(view: UrlView): Record<string, unknown> {
	return JSON.parse(boot.view_page(JSON.stringify(view)));
}

// the object switches' and lightshowMode's values
const switchValues = (get: (key: string) => unknown) => JSON.stringify(Object.fromEntries([...OBJECT_KINDS.map(([, key]) => key), 'lightshowMode'].map(key => [key, get(key)])));

// a switch set to false hides its kind
export function hiddenMask(get: (key: string) => unknown): number {
	return boot.hidden_mask(switchValues(get));
}

export function hiddenNames(get: (key: string) => unknown): string[] {
	return JSON.parse(boot.hidden_names(switchValues(get)));
}

// As the maps write it (case and Expert+ forgiven), or null.
export function normalizeDifficulty(name: unknown): string | null {
	if (name === undefined || name === null) return null;
	return boot.normalize_difficulty(String(name)) ?? null;
}

// A number, a guid (32 hex, dashes allowed), a BeatLeader playlist page, an API link (/playlist/guid/<guid>,
// /v2/playlist/<id>) or a link with ?playlist=; null when none.
export function parsePlaylistId(text: string | null | undefined): string | null {
	return boot.parse_playlist_id(text || '') ?? null;
}

export type MapSource = {hash: string; key?: undefined; zip?: undefined} | {key: string; hash?: undefined; zip?: undefined} | {zip: string; hash?: undefined; key?: undefined};

// The load a URL query names.
export type Target =
	| {kind: 'tarf'; path: string; map: string | null}
	| {kind: 'taLive'; playerId: string; socket: string | null}
	| {kind: 'live'; playerId: string}
	| {kind: 'mapScore'; scoreId: string; source: MapSource; difficulty: string | null; mode: string | null}
	| {kind: 'score'; scoreId: string; playlist: string | null}
	| {kind: 'link'; link: string; playlist: string | null}
	| {kind: 'files'; map: string; bsor: string}
	| {kind: 'playerScore'; id: string | null; hash: string | null; playerID: string; difficulty: string; mode: string; context: string}
	| {kind: 'preview'; source: MapSource; difficulty: string | null; mode: string | null}
	| {kind: 'playlist'; playlist: string};

// The load a URL query names, or null for the empty page. playerScore: the old player's ?id= / ?hash= with playerID;
// preview: ?id= / ?hash= / ?mapLink= without one; mapScore: a replay inside the map viewer (mapScoreQuery); live: a
// player's live stream (channel ids: letters, digits, _ and -, up to 32).
export function loadOf(params: URLSearchParams): Target | null {
	return JSON.parse(boot.load_of(params.toString()));
}

// A Replays field entry. {kind: 'page', query}: a link to this player or the old one, its parameters as this page's.
export function parseReplayQuery(text: string | null | undefined): ReplayQuery | QueryError {
	return JSON.parse(boot.parse_replay_query(text || ''));
}

// A Maps field entry. {kind: 'page', query}: a preview link of this player, its parameters.
export function parseMapQuery(text: string | null | undefined): MapQuery | QueryError {
	return JSON.parse(boot.parse_map_query(text || ''));
}

// Small broadcast settings stay convenient in links. Full settings objects belong in postMessage or a config file.
export function integrationPage(params: URLSearchParams): Record<string, unknown> {
	return JSON.parse(boot.integration_page(params.toString()));
}

// a map by its BeatSaver key, hash or zip link
export interface QuerySource {
	key?: string;
	hash?: string;
	zip?: string;
}

// the old JS player's names
export function previewQuery(source: QuerySource, difficulty?: string | null, mode?: string | null): string {
	return boot.preview_query(source.key, source.hash, source.zip, difficulty ?? undefined, mode ?? undefined);
}

// A replay inside the map viewer: the preview's query (a key or a hash: a zip or a local map has no leaderboard), then
// the score.
export function mapScoreQuery(source: {key?: string; hash?: string}, difficulty: string | null | undefined, mode: string | null | undefined, scoreId: string | number): string {
	return boot.map_score_query(source.key, source.hash, difficulty ?? undefined, mode ?? undefined, String(scoreId));
}

// {source, hash, difficulty, mode} of a map view
export interface MapViewKey {
	source?: {key?: string; hash?: string} | null;
	hash?: string | null;
	difficulty?: string | null;
	mode?: string | null;
}

const viewKey = (m: MapViewKey) => JSON.stringify([m.source?.key, m.source?.hash, m.hash, m.difficulty, m.mode].map(v => (typeof v === 'string' ? v : null)));

// The same map and difficulty: the song time carries over between them.
export function sameMapView(a: MapViewKey | null | undefined, b: MapViewKey | null | undefined): boolean {
	return !!a && !!b && boot.same_map_view(viewKey(a), viewKey(b));
}

export interface DifficultySet {
	characteristic: string;
	difficulties: {difficulty: string; rank: number; label?: string | null}[];
}

// The requested difficulty when the map has it, else the hardest of Standard, else of the first characteristic; null
// without a difficulty at all.
export function pickDifficulty(sets: DifficultySet[] | null | undefined, mode?: string | null, difficulty?: string | null): {characteristic: string; difficulty: string; requested: boolean} | null {
	return JSON.parse(boot.pick_difficulty(JSON.stringify(sets || []), mode ?? undefined, difficulty ?? undefined));
}
