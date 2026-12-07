// My maps' rules: crates/bsr-shell-library's mapsfolder as the lazy wasm package ./pkg-library (crates/bsr-library-web),
// loaded when My maps first shows (./maps-folder.svelte.ts).
import init, * as wasm from './pkg-library/bsr_library_web.js';

await init();

// 'map': an Info.dat in it; 'game': Beat Saber_Data in it; 'data': the levels folders in it; 'wip': CustomWIPLevels
// itself; 'levels': a folder of maps.
export type FolderKind = 'map' | 'game' | 'data' | 'wip' | 'levels';

export interface InfoDifficulty {
	difficulty: string | null;
	label: string | null;
}

export interface MapInfo {
	song: string;
	sub: string;
	artist: string;
	mapper: string;
	bpm: number;
	cover: string;
	songFile: string;
	environment: string;
	sets: {characteristic: string; difficulties: InfoDifficulty[]}[];
	// the Standard set's (else the first set's) difficulties in the game's order, and how many other sets there are
	badges: {characteristic: string; list: string[]; others: number};
}

export const classifyFolder = (name: string, children: string[]): FolderKind => wasm.classify_folder(name, JSON.stringify(children)) as FolderKind;

// An Info.dat's card (v2 / v4); null when it is no map info.
export const readMapInfo = (text: string): MapInfo | null => JSON.parse(wasm.read_map_info(text));

export const mapMatches = (folder: string, info: MapInfo, query: string): boolean => wasm.map_matches(folder, info.song, info.sub, info.artist, info.mapper, query);

export const modifiedAgo = (ms: number, now = Date.now()): string => wasm.modified_ago(ms, now);

// Newest Info.dat first, then by folder name.
export function sortMaps<T extends {modified: number; folder: string}>(maps: T[]): T[] {
	return maps.sort((a, b) => b.modified - a.modified || a.folder.localeCompare(b.folder));
}
