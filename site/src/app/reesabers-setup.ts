// The ReeSabers setups: crates/bsr-shell-reesabers as the wasm package ./pkg-reesabers (crates/bsr-reesabers-web).
// Loaded on the page's first ReeSabers use, `await import('./reesabers-setup.ts')`: no module of the startup graph
// imports it statically. Values cross as JSON.
import init, * as wasm from './pkg-reesabers/bsr_reesabers_web.js';
import type {Category, Origin, SetupModule, Source} from './reesabers-shown.ts';

await init();

export {ExtPlan} from './pkg-reesabers/bsr_reesabers_web.js';

const json = (v: unknown) => JSON.stringify(v) ?? 'null';

type Tables = Pick<SetupModule, 'MAX_GROUPS' | 'UNREADABLE_LINK' | 'CATEGORIES' | 'LISTS' | 'PARTS' | 'TAGS' | 'ROOT_NAMES' | 'COLOR_TYPES' | 'COLOR_SOURCES' | 'COLOR_INPUTS' | 'NOTES_COLOR' | 'TWEAK_INPUTS' | 'VISIBILITY_FLAGS' | 'SOURCES' | 'SCOPES' | 'SAVING' | 'KEPT' | 'LINK_COPIED' | 'SORTS' | 'FILE_CACHE'>;

export const {MAX_GROUPS, UNREADABLE_LINK, CATEGORIES, LISTS, PARTS, TAGS, ROOT_NAMES, COLOR_TYPES, COLOR_SOURCES, COLOR_INPUTS, NOTES_COLOR, TWEAK_INPUTS, VISIBILITY_FLAGS, SOURCES, SCOPES, SAVING, KEPT, LINK_COPIED, SORTS, FILE_CACHE}: Tables = JSON.parse(wasm.tables());

const categoryAt = (index: number | undefined): Category | null => (index === undefined ? null : (CATEGORIES[index] ?? null));

// the tables' own objects (the page compares categories), null for none
export const listOf: SetupModule['listOf'] = key => {
	const index = wasm.list_of(key);
	return index === undefined ? null : (LISTS[index] ?? null);
};
export const categoryOf: SetupModule['categoryOf'] = id => categoryAt(wasm.category_of(id));
export const categoryOfRoot: SetupModule['categoryOfRoot'] = rootType => categoryAt(wasm.category_of_root(rootType));

export const idOf = (v: unknown): number | null => wasm.id_of(v) ?? null;
export const normalizeRecord: SetupModule['normalizeRecord'] = p => JSON.parse(wasm.normalize_record(json(p)));
export const normalizeSetup: SetupModule['normalizeSetup'] = doc => JSON.parse(wasm.normalize_setup(json(doc)));
export const isEmpty: SetupModule['isEmpty'] = setup => wasm.is_empty(json(setup));
export const presetIds: SetupModule['presetIds'] = setup => Array.from(wasm.preset_ids(json(setup)));
export const newGroup: SetupModule['newGroup'] = (presetId, fileId) => JSON.parse(wasm.new_group(presetId, fileId));
export const encodeSetup: SetupModule['encodeSetup'] = setup => wasm.encode_setup(json(setup));
export const parseReesetupParam: SetupModule['parseReesetupParam'] = text => JSON.parse(wasm.parse_reesetup_param(text));
export const parseReesaberParam: SetupModule['parseReesaberParam'] = text => JSON.parse(wasm.parse_reesaber_param(text));
// `presets`: a Map presetId -> record
export const setupFromPresets: SetupModule['setupFromPresets'] = (entries, presets) => JSON.parse(wasm.setup_from_presets(json(entries), json([...presets])));
export const filesFor: SetupModule['filesFor'] = (preset, listKey) => JSON.parse(wasm.files_for(json(preset), listKey));
export const saveHint: SetupModule['saveHint'] = message => wasm.save_hint(message);

// which setup shows and what the page's link says
export const sourceOf: SetupModule['sourceOf'] = (link, setting) => wasm.source_of(json(link), setting) as Source;
export const effective: SetupModule['effective'] = (link, gameView, source, player, mine) => (wasm.effective(json(link), gameView, source, json(player), json(mine)) ?? null) as Origin | 'wait' | null;
export const readLink: SetupModule['readLink'] = params => JSON.parse(wasm.read_link(params.get('reesetup') ?? undefined, params.get('reesaber') ?? undefined));
export const resolveLink: SetupModule['resolveLink'] = (link, entries, presets) => {
	const {setup, error} = JSON.parse(wasm.resolve_link(link.text, json(entries), json([...presets])));
	return {link: {...link, setup, pending: false}, error};
};
export const autoOpens: SetupModule['autoOpens'] = (link, fromPlayer, slots) => wasm.auto_opens(json(link), fromPlayer, json(slots));

// the viewer's own setup and their BeatLeader profile
export const mirrorGroup: SetupModule['mirrorGroup'] = (setup, key, index) => JSON.parse(wasm.mirror_group(json(setup), key, index));
export const addFile: SetupModule['addFile'] = (setup, record, fileId, lists, source, link) => JSON.parse(wasm.add_file(json(setup), json(record), fileId, json(lists), source, json(link)));
export const saveReply: SetupModule['saveReply'] = (status, text) => JSON.parse(wasm.save_reply(status ?? undefined, text));
export const removeReply: SetupModule['removeReply'] = (status, text) => JSON.parse(wasm.remove_reply(status ?? undefined, text));
export const loadProfile: SetupModule['loadProfile'] = (status, text) => JSON.parse(wasm.load_profile(status ?? undefined, text));
export const profileLine: SetupModule['profileLine'] = (profile, supporter) => wasm.profile_line(json(profile), supporter);
// the replay player's saved setup (GET /player/{id}/reesabers), null for none
export const playerSetup: SetupModule['playerSetup'] = (status, text) => JSON.parse(wasm.player_setup(status ?? undefined, text));

// what the sub-tabs say
export const statusLines: SetupModule['statusLines'] = (tab, state) =>
	JSON.parse(wasm.status_lines(tab, json(state.link), state.gameView, state.source, json(state.player), json(state.mine), json(state.uploads), json(state.slots), state.failure, state.applyError, state.linkError));
export const playerLine: SetupModule['playerLine'] = (player, gameView, source, link, presets) =>
	JSON.parse(wasm.player_line(json(player), player ? player.name : '', gameView, source, json(link), json([...presets])));
export const mineNote: SetupModule['mineNote'] = (link, gameView, source, player, mine) => {
	const note = wasm.mine_note(json(link), gameView, source, json(player), json(mine));
	return note === undefined ? null : JSON.parse(note);
};

// the portal's answers: an error's text (`status` an HTTP error's, else `error` the request's message; a record with
// neither: no preset record), the module's leave-outs and first drawn saber
export const recordError: SetupModule['recordError'] = (presetId, status, error) => wasm.record_error(presetId, status ?? undefined, error ?? undefined);
export const fileError: SetupModule['fileError'] = (link, status, error) => wasm.file_error(link, status ?? undefined, error ?? undefined);
export const browseError: SetupModule['browseError'] = (status, error) => wasm.browse_error(status ?? undefined, error ?? undefined);
// the browser's GET /reepresets and its page (a 2xx's text)
export const browseUrl: SetupModule['browseUrl'] = (api, tab, q) => wasm.browse_url(api, tab, q.search, q.sort, q.order === 'desc', q.parts, q.tags, q.page);
export const browsePage: SetupModule['browsePage'] = text => JSON.parse(wasm.browse_page(text));
export const leaveOut: SetupModule['leaveOut'] = (setup, missing, known) => JSON.parse(wasm.leave_out(json(setup), json([...missing]), [...known]));
export const firstSaber: SetupModule['firstSaber'] = slots => wasm.first_saber(json(slots)) ?? null;
