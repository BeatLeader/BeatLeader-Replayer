// The playlists' rules: crates/bsr-shell-library as the wasm package ./pkg-library (crates/bsr-library-web). Loaded
// with the page's first playlist or "Add to playlist" (../islands/playlist/lazy.ts), no module of the startup graph
// imports it statically. Values cross as JSON; the island receives this module as its `library` service.
import init, * as wasm from './pkg-library/bsr_library_web.js';
import {parsePlaylistId} from './query.ts';
import type {Board, Library, LocalRead} from '../islands/playlist/library.ts';

await init();

const json = (v: unknown) => JSON.stringify(v) ?? 'null';
const parse = <T>(text: string): T => JSON.parse(text);
const take = <T>(list: T[], indices: Iterable<number>) => Array.from(indices, i => list[i]);
const text = (v: unknown) => (typeof v === 'string' ? v : undefined);

export const DIFFICULTY_MODES: Library['DIFFICULTY_MODES'] = parse(wasm.difficulty_modes());
export const difficultyMode: Library['difficultyMode'] = setting => wasm.difficulty_mode(text(setting));

// A .bplist or .bsorlist file: {id} (a BeatLeader playlist by its sync URL), else a local playlist {playlist, items}.
// A text that isn't JSON throws the browser's own error.
export function readBplist(source: string, fileName: string): LocalRead {
	const read: LocalRead & {error?: string} = parse(wasm.read_bplist(source, fileName || '', parsePlaylistId));
	if (read.error !== undefined) {
		JSON.parse(source);
		throw new SyntaxError(read.error);
	}
	if ('playlist' in read && read.playlist) read.playlist.items = read.items;
	return read;
}

export const websiteUrl: Library['websiteUrl'] = host => wasm.website_url(host);
// a row's difficulty badge: [text, color or null] (`mode`: the characteristic, a falsy one as Standard)
export const difficultyBadge: Library['difficultyBadge'] = (difficulty, mode) => parse(wasm.difficulty_badge(String(difficulty), mode ? String(mode) : ''));
export const isGuid: Library['isGuid'] = id => wasm.is_guid(id);
export const readPath: Library['readPath'] = id => wasm.read_path(id);
export const openError: Library['openError'] = (status, guid) => wasm.open_error(status, guid);

// ---- a map playlist's entries
export const scoresPath: Library['scoresPath'] = (playlistId, itemIds, pick, mode) => wasm.scores_path(playlistId, Float64Array.from(itemIds), String(pick), mode);
export const pickScore: Library['pickScore'] = (scores, pick) => {
	const i = wasm.pick_score(json(scores), String(pick));
	return i === undefined ? undefined : scores[i];
};
export const hardestBoard = (boards: Board[]): Board | null => {
	const i = wasm.hardest_board_of(json(boards));
	return i === undefined ? null : (boards[i] ?? null);
};
export const playOrder = (boards: Board[]): Board[] => take(boards, wasm.play_order_of(json(boards)));
export const modeBoards = (boards: Board[], picked: unknown, mode: string): Board[] => take(boards, wasm.mode_boards_of(json(boards), json(picked), mode));
// [{board, entry}]: the boards a map plays, each with the item's entry /scores returned for it (`own`), else null
export const boardPlan: Library['boardPlan'] = (boards, picked, mode, own) => parse<[number, number | null][]>(wasm.board_plan(json(boards), json(picked), mode, json(own))).map(([board, entry]) => ({board: boards[board], entry: entry === null ? null : own[entry]}));
export const boardEntry: Library['boardEntry'] = (itemId, song, board, score) => parse(wasm.board_entry(itemId, json(song), json(board), json(score ?? null)));
export const entryOrder: Library['entryOrder'] = (itemIds, entries) => take(entries, wasm.entry_order(Float64Array.from(itemIds), Float64Array.from(entries, e => e.itemId!)));
export const scoresFailedMessage: Library['scoresFailedMessage'] = (status, pick) => wasm.scores_failed_message(status, String(pick));

// ---- the panel's head and edits
export const header: Library['header'] = (playlist, opened, loggedIn, website) => parse(wasm.header(json(playlist), opened, !!loggedIn, website, Date.now()));
// [title, description], null when nothing changes
export const infoChange: Library['infoChange'] = (titleInput, descriptionInput, title, description) => parse(wasm.info_change(titleInput, descriptionInput, title, description));
export const noteChange: Library['noteChange'] = (note, description) => wasm.note_change(note, description);
// the request {method, path, body} of an edit
export const editRequest: Library['editRequest'] = edit => parse(wasm.edit_request(json(edit)));
export const moved: Library['moved'] = (count, from, target, after) => parse(wasm.moved(count, from, target, after));
export const isNextRevision: Library['isNextRevision'] = (revision, answer) => wasm.is_next_revision(typeof revision === 'number' ? revision : undefined, json(answer));
export const coverTooBig: Library['coverTooBig'] = bytes => wasm.cover_too_big(bytes);
export const errorText: Library['errorText'] = (status, body, fallback) => wasm.error_text(status, text(body) ?? '', fallback);
export const saveError: Library['saveError'] = (status, body) => wasm.save_error(status, text(body) ?? '');
export const copyMessage: Library['copyMessage'] = skipped => wasm.copy_message(Number(skipped) || 0);
export const copyError: Library['copyError'] = (status, body) => wasm.copy_error(status, text(body) ?? '');

// ---- votes
export const voteRunning: Library['voteRunning'] = vote => wasm.vote_running(json(vote), Date.now());
export const votePath: Library['votePath'] = (playlistId, serverId, voteId, action = '') => wasm.vote_path(playlistId, serverId, voteId, action);
export const voteTime: Library['voteTime'] = vote => wasm.vote_time(json(vote), Date.now());
export const togglePick: Library['togglePick'] = (vote, picks, option) => Array.from(wasm.toggle_pick(json(vote), Float64Array.from(picks), option));
export const canPick: Library['canPick'] = (vote, loggedIn) => wasm.can_pick(json(vote), !!loggedIn, Date.now());
export const hasVoted: Library['hasVoted'] = vote => wasm.has_voted(json(vote));
// {box: {question, time, picks, voters, votesFinal, controls, note}, options: [{id, itemId, pick, tally}]}
export const voteView: Library['voteView'] = (vote, picks, viewer) => parse(wasm.vote_view(json(vote), Float64Array.from(picks), json(viewer), Date.now()));
export const ballotMessage: Library['ballotMessage'] = (count, voted) => wasm.ballot_message(count, voted);
export const ballotError: Library['ballotError'] = (status, body) => wasm.ballot_error(status, text(body) ?? '');
export const endError: Library['endError'] = (status, body) => wasm.end_error(status, text(body) ?? '');

// ---- "Add to playlist"
export const editablePlaylists: Library['editablePlaylists'] = list => take(list, wasm.editable_playlists(json(list), Date.now()));
export const entryIndex: Library['entryIndex'] = (playlist, replay) => wasm.entry_index(json(playlist), json(replay));
export const pickerRows: Library['pickerRows'] = (playlists, replay, website) => parse(wasm.picker_rows(json(playlists), json(replay), website));
export const pickerNote: Library['pickerNote'] = (playlists, replay) => parse(wasm.picker_note(json(playlists), json(replay)));
export const noteHint: Library['noteHint'] = (playlists, replay, saved) => wasm.note_hint(json(playlists), json(replay), saved);
// [[playlist index, item index]]
export const noteTargets: Library['noteTargets'] = (playlists, replay, note) => parse(wasm.note_targets(json(playlists), json(replay), note));
export const addBody: Library['addBody'] = (replay, note) => parse(wasm.add_body(json(replay), note));
export const createBody: Library['createBody'] = (title, replay, note) => parse(wasm.create_body(title, json(replay), note));
