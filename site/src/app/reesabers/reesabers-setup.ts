// The ReeSabers setups: crates/bsr-shell-reesabers as the lazy wasm package ./pkg-reesabers.
import init, * as wasm from "../pkg-reesabers/bsr_reesabers_web.js";
import type { Category, Origin, SetupModule, Source } from "./types.ts";

await init();

export { ExtPlan } from "../pkg-reesabers/bsr_reesabers_web.js";

const json = (v: unknown) => JSON.stringify(v) ?? "null";

type Tables = Pick<
  SetupModule,
  | "MAX_GROUPS"
  | "UNREADABLE_LINK"
  | "CATEGORIES"
  | "LISTS"
  | "PARTS"
  | "TAGS"
  | "ROOT_NAMES"
  | "COLOR_TYPES"
  | "COLOR_SOURCES"
  | "COLOR_INPUTS"
  | "NOTES_COLOR"
  | "TWEAK_INPUTS"
  | "VISIBILITY_FLAGS"
  | "VISIBILITY_MODES"
  | "VISIBILITY_ADVANCED"
  | "VISIBILITY_SHOWN"
  | "VISIBILITY_LAYERS"
  | "SOURCES"
  | "SCOPES"
  | "SAVING"
  | "KEPT"
  | "LINK_COPIED"
  | "PICK_CHECKING"
  | "PICK_LOG_IN"
  | "PICK_SUPPORTERS"
  | "SORTS"
  | "FILE_CACHE"
  | "EFFECTS"
  | "EFFECT_MODES"
  | "EFFECT_CUSTOM"
  | "LOCAL_HINT"
  | "LOCAL_URL_INVALID"
  | "MAX_LOCAL_BYTES"
>;

export const {
  MAX_GROUPS,
  UNREADABLE_LINK,
  CATEGORIES,
  LISTS,
  PARTS,
  TAGS,
  ROOT_NAMES,
  COLOR_TYPES,
  COLOR_SOURCES,
  COLOR_INPUTS,
  NOTES_COLOR,
  TWEAK_INPUTS,
  VISIBILITY_FLAGS,
  VISIBILITY_MODES,
  VISIBILITY_ADVANCED,
  VISIBILITY_SHOWN,
  VISIBILITY_LAYERS,
  SOURCES,
  SCOPES,
  SAVING,
  KEPT,
  LINK_COPIED,
  PICK_CHECKING,
  PICK_LOG_IN,
  PICK_SUPPORTERS,
  SORTS,
  FILE_CACHE,
  EFFECTS,
  EFFECT_MODES,
  EFFECT_CUSTOM,
  LOCAL_HINT,
  LOCAL_URL_INVALID,
  MAX_LOCAL_BYTES,
}: Tables = JSON.parse(wasm.tables());

const categoryAt = (index: number | undefined): Category | null =>
  index === undefined ? null : (CATEGORIES[index] ?? null);

export const listOf: SetupModule["listOf"] = (key) => {
  const index = wasm.list_of(key);
  return index === undefined ? null : (LISTS[index] ?? null);
};
export const categoryOf: SetupModule["categoryOf"] = (id) =>
  categoryAt(wasm.category_of(id));
export const categoryOfRoot: SetupModule["categoryOfRoot"] = (rootType) =>
  categoryAt(wasm.category_of_root(rootType));

export const idOf = (v: unknown): number | null => wasm.id_of(v) ?? null;
export const normalizeRecord: SetupModule["normalizeRecord"] = (p) =>
  JSON.parse(wasm.normalize_record(json(p)));
export const normalizeSetup: SetupModule["normalizeSetup"] = (doc) =>
  JSON.parse(wasm.normalize_setup(json(doc)));
export const isEmpty: SetupModule["isEmpty"] = (setup) =>
  wasm.is_empty(json(setup));
export const presetIds: SetupModule["presetIds"] = (setup) =>
  Array.from(wasm.preset_ids(json(setup)));
export const newGroup: SetupModule["newGroup"] = (presetId, fileId) =>
  JSON.parse(wasm.new_group(presetId, fileId));
export const encodeSetup: SetupModule["encodeSetup"] = (setup) =>
  wasm.encode_setup(json(setup));
export const parseReesetupParam: SetupModule["parseReesetupParam"] = (text) =>
  JSON.parse(wasm.parse_reesetup_param(text));
export const parseReesaberParam: SetupModule["parseReesaberParam"] = (text) =>
  JSON.parse(wasm.parse_reesaber_param(text));
export const setupFromPresets: SetupModule["setupFromPresets"] = (
  entries,
  presets,
) => JSON.parse(wasm.setup_from_presets(json(entries), json([...presets])));
export const filesFor: SetupModule["filesFor"] = (preset, listKey) =>
  JSON.parse(wasm.files_for(json(preset), listKey));
export const saveHint: SetupModule["saveHint"] = (message) =>
  wasm.save_hint(message);

export const sourceOf: SetupModule["sourceOf"] = (link, setting) =>
  wasm.source_of(json(link), setting) as Source;
export const showControl: SetupModule["showControl"] = (
  source,
  gameView,
  player,
) =>
  JSON.parse(
    wasm.show_control(
      source,
      gameView,
      json(player),
      player ? player.name : "",
    ),
  );
export const effective: SetupModule["effective"] = (
  link,
  gameView,
  source,
  player,
  mine,
) =>
  (wasm.effective(json(link), gameView, source, json(player), json(mine)) ??
    null) as Origin | "wait" | null;
export const readLink: SetupModule["readLink"] = (params) =>
  JSON.parse(
    wasm.read_link(
      params.get("reesetup") ?? undefined,
      params.get("reesaber") ?? undefined,
    ),
  );
export const resolveLink: SetupModule["resolveLink"] = (
  link,
  entries,
  presets,
) => {
  const { setup, error } = JSON.parse(
    wasm.resolve_link(link.text, json(entries), json([...presets])),
  );
  return { link: { ...link, setup, pending: false }, error };
};
export const autoOpens: SetupModule["autoOpens"] = (link, fromPlayer, slots) =>
  wasm.auto_opens(json(link), fromPlayer, json(slots));

export const mirrorGroup: SetupModule["mirrorGroup"] = (setup, key, index) =>
  JSON.parse(wasm.mirror_group(json(setup), key, index));
export const addFile: SetupModule["addFile"] = (
  setup,
  record,
  fileId,
  lists,
  source,
  link,
) =>
  JSON.parse(
    wasm.add_file(
      json(setup),
      json(record),
      fileId,
      json(lists),
      source,
      json(link),
    ),
  );
export const copyOtherHand: SetupModule["copyOtherHand"] = (setup, key) =>
  JSON.parse(wasm.copy_other_hand(json(setup), key));
export const copyHand: SetupModule["copyHand"] = (setup, key) =>
  JSON.parse(wasm.copy_hand(json(setup), key));
export const effectTitle: SetupModule["effectTitle"] = (key, mode) =>
  wasm.effect_title(key, mode);

export const readLocal: SetupModule["readLocal"] = (bytes, fileName, url) =>
  JSON.parse(wasm.read_local(bytes, fileName, url ?? undefined));
export const localRecordOf: SetupModule["localRecordOf"] = (record) =>
  JSON.parse(wasm.local_record_of(json(record)));
export const localOrigin: SetupModule["localOrigin"] = (record) =>
  wasm.local_origin(json(record)) ?? null;
export const addLocal: SetupModule["addLocal"] = (
  setup,
  record,
  source,
  link,
) => JSON.parse(wasm.add_local(json(setup), json(record), source, json(link)));
export const localUrl: SetupModule["localUrl"] = (text) =>
  JSON.parse(wasm.local_url(text));
export const urlFileName: SetupModule["urlFileName"] = (url) =>
  wasm.url_file_name(url);
export const localUrlError: SetupModule["localUrlError"] = (
  url,
  status,
  tooBig = false,
) => wasm.local_url_error(url, status ?? undefined, tooBig);
export const localMissing: SetupModule["localMissing"] = (record) =>
  wasm.local_missing(json(record ?? null));
export const localNotKept: SetupModule["localNotKept"] = (record) =>
  wasm.local_not_kept(json(record));
export const localNotice: SetupModule["localNotice"] = (setup, presets) =>
  wasm.local_notice(json(setup), json([...presets])) ?? null;
export const localIds: SetupModule["localIds"] = (setup) =>
  Array.from(wasm.local_ids(json(setup)));

export const saveReply: SetupModule["saveReply"] = (status, text) =>
  JSON.parse(wasm.save_reply(status ?? undefined, text));
export const removeReply: SetupModule["removeReply"] = (status, text) =>
  JSON.parse(wasm.remove_reply(status ?? undefined, text));
export const loadProfile: SetupModule["loadProfile"] = (status, text) =>
  JSON.parse(wasm.load_profile(status ?? undefined, text));
export const profileLine: SetupModule["profileLine"] = (profile, supporter) =>
  wasm.profile_line(json(profile), supporter);
export const playerSetup: SetupModule["playerSetup"] = (status, text) =>
  JSON.parse(wasm.player_setup(status ?? undefined, text));

export const statusLines: SetupModule["statusLines"] = (tab, state) =>
  JSON.parse(
    wasm.status_lines(
      tab,
      json(state.link),
      state.gameView,
      state.source,
      json(state.player),
      json(state.mine),
      json(state.uploads),
      json(state.slots),
      state.failure,
      state.applyError,
      state.linkError,
      state.vivifyMap,
    ),
  );
export const playerLine: SetupModule["playerLine"] = (
  player,
  gameView,
  presets,
) =>
  JSON.parse(
    wasm.player_line(
      json(player),
      player ? player.name : "",
      gameView,
      json([...presets]),
    ),
  );
export const mineNote: SetupModule["mineNote"] = (
  link,
  gameView,
  source,
  player,
  mine,
) => {
  const note = wasm.mine_note(
    json(link),
    gameView,
    source,
    json(player),
    json(mine),
  );
  return note === undefined ? null : JSON.parse(note);
};

export const recordError: SetupModule["recordError"] = (
  presetId,
  status,
  error,
) => wasm.record_error(presetId, status ?? undefined, error ?? undefined);
export const fileError: SetupModule["fileError"] = (link, status, error) =>
  wasm.file_error(link, status ?? undefined, error ?? undefined);
export const browseError: SetupModule["browseError"] = (status, error) =>
  wasm.browse_error(status ?? undefined, error ?? undefined);
export const browseUrl: SetupModule["browseUrl"] = (api, tab, q) =>
  wasm.browse_url(
    api,
    tab,
    q.search,
    q.sort,
    q.order === "desc",
    q.parts,
    q.tags,
    q.page,
  );
export const browsePage: SetupModule["browsePage"] = (text) =>
  JSON.parse(wasm.browse_page(text));
export const leaveOut: SetupModule["leaveOut"] = (setup, missing, known) =>
  JSON.parse(wasm.leave_out(json(setup), json([...missing]), [...known]));
export const firstSaber: SetupModule["firstSaber"] = (slots) =>
  wasm.first_saber(json(slots)) ?? null;
