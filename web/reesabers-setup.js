// ReeSabers setups as BeatLeader's profile API keeps them (SetupDocument): the mod's equipped lists (ReeSabers-Core
// EquippedPresets), each an ordered stack of up to four groups (ModuleGroupConfig: a preset file, ColorSettings, Tweaks,
// IgnoreSmoothing, Visibility). Pure data: no page, no network. The server clamps as normalizeGroup does and stores the
// normalized copy, so a setup is always rendered after normalizeSetup.

export const VERSION = 1;
export const MAX_GROUPS = 4;
// the page's note for a ?reesetup= it can't read
export const UNREADABLE_LINK = "The link's ReeSabers setup couldn't be read.";

// EquipCategory with the preset file root types each takes (ReeSabersRootType) and the presets list's Parts bit
// (ReeSabersParts). `note`: why a category isn't drawn, or where a drawn one shows. `shown: false`: the page leaves the
// category out (its lists stay in the setup and are saved with it).
export const CATEGORIES = [
	{id: 'sabers', name: 'Sabers', roots: [0], part: 1, lists: ['leftSabers', 'rightSabers'], drawn: true},
	{id: 'notes', name: 'Notes', roots: [7, 8, 9, 10, 11, 13], part: 2, lists: ['leftNotes', 'rightNotes'], drawn: true},
	{id: 'bombs', name: 'Bombs', roots: [12], part: 4, lists: ['bombs'], drawn: true},
	{id: 'controllers', name: 'Controllers', roots: [1], part: 8, lists: ['leftControllers', 'rightControllers'], note: "Replays don't record the controllers.", shown: false},
	{id: 'menu', name: 'Menu', roots: [4, 5, 6], part: 16, lists: ['leftMenu', 'rightMenu'], note: 'Menu pointers show only in menus and the pause screen.', shown: false},
	{id: 'platform', name: 'Platform', roots: [2], part: 32, lists: ['platform'], drawn: true},
	{id: 'headset', name: 'Headset', roots: [3], part: 64, lists: ['headset'], drawn: true, note: 'Shows in the free camera and mirrors, never in first person.'},
];

// The SetupDocument's lists in its order; notes are per note color (left = color A).
export const LISTS = [
	{key: 'leftSabers', category: 'sabers', name: 'Left saber'},
	{key: 'rightSabers', category: 'sabers', name: 'Right saber'},
	{key: 'leftNotes', category: 'notes', name: 'Left notes (color A)'},
	{key: 'rightNotes', category: 'notes', name: 'Right notes (color B)'},
	{key: 'bombs', category: 'bombs', name: 'Bombs'},
	{key: 'leftControllers', category: 'controllers', name: 'Left controller'},
	{key: 'rightControllers', category: 'controllers', name: 'Right controller'},
	{key: 'leftMenu', category: 'menu', name: 'Left menu'},
	{key: 'rightMenu', category: 'menu', name: 'Right menu'},
	{key: 'platform', category: 'platform', name: 'Platform'},
	{key: 'headset', category: 'headset', name: 'Headset'},
];

export const PARTS = CATEGORIES.map(c => ({bit: c.part, name: c.name}));
// ReeSabersTags
export const TAGS = [
	{bit: 1, name: 'Minimal'},
	{bit: 2, name: 'For videos'},
	{bit: 4, name: 'GPU heavy'},
	{bit: 8, name: 'Recreation'},
	{bit: 16, name: 'Scenery'},
];
// ROOT_NAMES[rootType]: RootType (ReeSabers-Core Models/RootType.cs)
export const ROOT_NAMES = ['Saber', 'Controller', 'Platform', 'Headset', 'Menu pointer', 'Menu laser', 'Menu cursor', 'Note body', 'Note arrow', 'Note dot', 'Chain head', 'Chain link', 'Bomb', 'Chain tail'];

// ColorTransformType, NotesColorSource
export const COLOR_TYPES = ['Original', 'Hue override', 'Hue shift', 'Notes color'];
export const COLOR_SOURCES = ['Same hand', 'Opposite hand', 'Left', 'Right'];

// The mod's editor inputs (ColorTransformPicker, TweaksPicker): `slider` the slider's range (SliderField.OverrideBounds),
// `field` the range a typed value may take (NumberInputContext Min/MaxValue), `percent` shown as value · 100 without
// decimals, `types` the color modes that show it (all when absent).
export const COLOR_INPUTS = [
	{key: 'fakeGlowMultiplier', label: 'Glow', slider: [0, 1], field: [0, 2], percent: true},
	{key: 'hue', label: 'Hue', slider: [0, 1], field: [0, 1], types: [1, 2]},
	{key: 'saturation', label: 'Saturation', slider: [0, 1], field: [0, 5], types: [1, 2]},
	{key: 'value', label: 'Value', slider: [0, 1], field: [0, 1], types: [1, 2]},
	{key: 'hueShiftPerSecond', label: 'Hue scroll', slider: [-1, 1], field: [-2, 2], types: [1, 2]},
];
// the color mode that shows the color source
export const NOTES_COLOR = 3;
export const TWEAKS = [
	['scaleMultiplier', 'Scale'],
	['thicknessMultiplier', 'Thickness'],
	['blurMultiplier', 'Motion blur'],
	['trailLengthMultiplier', 'Trail length'],
	['trailWidthMultiplier', 'Tip trail width'],
	['particlesCountMultiplier', 'Particles count'],
	['distortionMultiplier', 'Distortion'],
];
export const TWEAK_MAX = 10;
const TWEAK_SLIDERS = {scaleMultiplier: [0.1, 2], thicknessMultiplier: [0, 1], blurMultiplier: [0, 1]};
export const TWEAK_INPUTS = TWEAKS.map(([key, label]) => ({key, label, slider: TWEAK_SLIDERS[key] || [0, 2], field: [key === 'scaleMultiplier' ? 0.01 : 0, TWEAK_MAX], percent: true}));
export const VISIBILITY_FLAGS = [
	['hmd', 'Headset view'],
	['desktop', 'Desktop view'],
	['reflections', 'Reflections'],
	['inGame', 'In songs'],
	['inMenu', 'In the menu'],
	['inVR', 'In VR'],
	['inFPFC', 'In FPFC'],
];

// ColorControllerSettings.Identity, TweaksConfig.Identity, VisibilitySettings.Everything (layerOverride null: the mod's
// default, VisibilityLayer.Saber)
export function identityColor() {
	return {type: 0, hue: 0, saturation: 1, value: 1, hueShiftPerSecond: 0, fakeGlowMultiplier: 1, colorSource: 0};
}
export function identityTweaks() {
	return Object.fromEntries(TWEAKS.map(([k]) => [k, 1]));
}
export function everything() {
	return {mode: 0, hmd: true, desktop: true, reflections: true, layerOverride: null, inGame: true, inMenu: true, inVR: true, inFPFC: true};
}

export function listOf(key) {
	return LISTS.find(l => l.key === key) || null;
}
export function categoryOf(id) {
	return CATEGORIES.find(c => c.id === id) || null;
}
// The category a preset file of this root type goes into: an integer one of the categories takes, else null.
export function categoryOfRoot(rootType) {
	return (Number.isInteger(rootType) && CATEGORIES.find(c => c.roots.includes(rootType))) || null;
}

const num = (v, d) => (typeof v === 'number' && Number.isFinite(v) ? v : typeof v === 'string' && v.trim() !== '' && Number.isFinite(Number(v)) ? Number(v) : d);
const clamp = (v, lo, hi, d) => Math.min(hi, Math.max(lo, num(v, d)));
const enumOf = v => {
	const n = num(v, 0);
	return Number.isInteger(n) && n >= 0 && n <= 3 ? n : 0;
};
const bool = (v, d) => (typeof v === 'boolean' ? v : d);
const isId = v => Number.isSafeInteger(v) && v > 0;

// A preset or file id as it comes in (a number or its text): a positive safe integer, else null.
export function idOf(v) {
	const n = num(v, NaN);
	return isId(n) ? n : null;
}
const id = idOf;

// A preset record as it comes in (the presets list, /reepreset/<id>/viewer, a setup answer's `presets`) with numbers
// for its ids and root types: {id, name, author, files: [{id, name, rootType, link}]}, null without a valid id. Files
// without a valid id are left out; a root type no category takes is null.
export function normalizeRecord(p) {
	if (!p || typeof p !== 'object' || id(p.id) === null) return null;
	const files = (Array.isArray(p.files) ? p.files : []).filter(f => f && typeof f === 'object' && id(f.id) !== null);
	const root = v => {
		const n = num(v, NaN);
		return categoryOfRoot(n) ? n : null;
	};
	return {id: id(p.id), name: p.name, author: p.author, files: files.map(f => ({id: id(f.id), name: f.name, rootType: root(f.rootType), link: f.link}))};
}

export function normalizeColor(c) {
	const s = c && typeof c === 'object' ? c : {};
	return {
		type: enumOf(s.type),
		hue: clamp(s.hue, -1, 1, 0),
		saturation: clamp(s.saturation, 0, 10, 1),
		value: clamp(s.value, 0, 10, 1),
		hueShiftPerSecond: clamp(s.hueShiftPerSecond, -10, 10, 0),
		fakeGlowMultiplier: clamp(s.fakeGlowMultiplier, 0, 10, 1),
		colorSource: enumOf(s.colorSource),
	};
}

export function normalizeTweaks(t) {
	const s = t && typeof t === 'object' ? t : {};
	return Object.fromEntries(TWEAKS.map(([k]) => [k, clamp(s[k], 0, TWEAK_MAX, 1)]));
}

export function normalizeVisibility(v) {
	if (!v || typeof v !== 'object') return everything();
	const d = everything();
	const layer = num(v.layerOverride, NaN);
	return {
		mode: v.mode === 1 ? 1 : 0,
		hmd: bool(v.hmd, d.hmd),
		desktop: bool(v.desktop, d.desktop),
		reflections: bool(v.reflections, d.reflections),
		layerOverride: Number.isInteger(layer) && layer >= 0 && layer <= 31 ? layer : null,
		inGame: bool(v.inGame, d.inGame),
		inMenu: bool(v.inMenu, d.inMenu),
		inVR: bool(v.inVR, d.inVR),
		inFPFC: bool(v.inFPFC, d.inFPFC),
	};
}

// null when it names no preset file
export function normalizeGroup(g) {
	if (!g || typeof g !== 'object') return null;
	const presetId = id(g.presetId);
	const fileId = id(g.fileId);
	if (presetId === null || fileId === null) return null;
	return {
		presetId,
		fileId,
		colorSettings: normalizeColor(g.colorSettings),
		tweaks: normalizeTweaks(g.tweaks),
		ignoreSmoothing: g.ignoreSmoothing === true,
		visibility: normalizeVisibility(g.visibility),
	};
}

export function emptySetup() {
	return {version: VERSION, equipped: Object.fromEntries(LISTS.map(l => [l.key, []]))};
}

// Every list present, at most MAX_GROUPS groups each, the groups normalized; unknown lists dropped.
export function normalizeSetup(doc) {
	const out = emptySetup();
	const eq = doc && typeof doc === 'object' && doc.equipped && typeof doc.equipped === 'object' ? doc.equipped : {};
	for (const l of LISTS) {
		const list = Array.isArray(eq[l.key]) ? eq[l.key] : [];
		out.equipped[l.key] = list.map(normalizeGroup).filter(Boolean).slice(0, MAX_GROUPS);
	}
	return out;
}

export function isEmpty(setup) {
	return !setup || LISTS.every(l => !setup.equipped[l.key] || setup.equipped[l.key].length === 0);
}

export function groupCount(setup) {
	return setup ? LISTS.reduce((n, l) => n + ((setup.equipped[l.key] || []).length || 0), 0) : 0;
}

// A group the page adds: Identity but the notes' colors on the same hand, so a preset follows the replay's colors (a
// missing colorSettings stays the mod's Identity, Original).
export function newGroup(presetId, fileId) {
	const g = normalizeGroup({presetId, fileId});
	if (g) g.colorSettings.type = 3;
	return g;
}

// A group without the values normalizeGroup fills in (the link stays short; decoding restores them).
function compactGroup(g) {
	const out = {presetId: g.presetId, fileId: g.fileId};
	const changed = (v, d) => Object.fromEntries(Object.entries(v).filter(([k, x]) => x !== d[k]));
	const parts = [
		['colorSettings', changed(g.colorSettings, identityColor())],
		['tweaks', changed(g.tweaks, identityTweaks())],
		['visibility', changed(g.visibility, everything())],
	];
	for (const [k, v] of parts) if (Object.keys(v).length) out[k] = v;
	if (g.ignoreSmoothing) out.ignoreSmoothing = true;
	return out;
}

// A SetupDocument for a link: base64url of its JSON (UTF-8), empty lists and default values left out. decodeSetup:
// null for anything else, another version included.
export function encodeSetup(setup) {
	const doc = normalizeSetup(setup);
	const equipped = Object.fromEntries(LISTS.filter(l => doc.equipped[l.key].length).map(l => [l.key, doc.equipped[l.key].map(compactGroup)]));
	const bytes = new TextEncoder().encode(JSON.stringify({version: VERSION, equipped}));
	let s = '';
	for (const b of bytes) s += String.fromCharCode(b);
	return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function decodeSetup(text) {
	try {
		const t = String(text || '').replace(/-/g, '+').replace(/_/g, '/');
		const bin = atob(t + '='.repeat((4 - (t.length % 4)) % 4));
		const doc = JSON.parse(new TextDecoder().decode(Uint8Array.from(bin, c => c.charCodeAt(0))));
		return doc && typeof doc === 'object' && doc.version === VERSION && doc.equipped && typeof doc.equipped === 'object' ? normalizeSetup(doc) : null;
	} catch (e) {
		return null;
	}
}

// ?reesaber=<id>[.<fileId>][,<id>[.<fileId>]...] -> [{presetId, fileId (null: every file)}]; an entry whose ids
// aren't positive safe integers is left out.
export function parseReesaberParam(text) {
	return String(text || '')
		.split(',')
		.map(s => s.trim())
		.filter(Boolean)
		.map(s => {
			const m = /^(\d+)(?:\.(\d+))?$/.exec(s);
			const e = m && {presetId: Number(m[1]), fileId: m[2] === undefined ? null : Number(m[2])};
			return e && isId(e.presetId) && (e.fileId === null || isId(e.fileId)) ? e : null;
		})
		.filter(Boolean);
}

// ?reesetup=: 'player' | 'mine' | 'none' as a source, else an encoded setup ({setup}); {unreadable: true} for anything
// else (a truncated or broken link, another version), null when absent.
export function parseReesetupParam(text) {
	const t = String(text || '').trim();
	if (!t) return null;
	if (t === 'player' || t === 'mine' || t === 'none') return {source: t};
	const setup = decodeSetup(t);
	return setup ? {setup} : {unreadable: true};
}

// The files of a preset (a normalizeRecord record) a list takes.
export function filesFor(preset, listKey) {
	const list = listOf(listKey);
	const cat = list && categoryOf(list.category);
	if (!preset || !Array.isArray(preset.files) || !cat) return [];
	return preset.files.filter(f => f && cat.roots.includes(f.rootType));
}

// A setup from whole presets (?reesaber=): each picked file, or each of a preset's files, in its category's lists (both
// hands, group 0, newGroup's settings); a category already filled by an earlier entry keeps it. `presets`: id ->
// normalizeRecord record; a record or file without a valid id is skipped.
export function setupFromPresets(entries, presets) {
	const setup = emptySetup();
	for (const e of entries) {
		const p = presets.get(e.presetId);
		if (!p || !isId(p.id) || !Array.isArray(p.files)) continue;
		const files = p.files.filter(f => f && isId(f.id) && (e.fileId === null || f.id === e.fileId));
		for (const f of files) {
			const cat = categoryOfRoot(f.rootType);
			if (!cat) continue;
			for (const key of cat.lists) {
				if (setup.equipped[key].length === 0) setup.equipped[key].push(newGroup(p.id, f.id));
			}
		}
	}
	return setup;
}

// Whether the setup equips anything on a saber.
export function hasSabers(setup) {
	return !!setup && setup.equipped.leftSabers.length + setup.equipped.rightSabers.length > 0;
}

// The categories of a setup the module doesn't draw yet, for the page's note: [name].
export function notDrawn(setup) {
	if (!setup) return [];
	return CATEGORIES.filter(c => !c.drawn && c.lists.some(k => setup.equipped[k].length)).map(c => c.name.toLowerCase());
}

// The preset ids a setup names.
export function presetIds(setup) {
	const ids = new Set();
	if (setup) for (const l of LISTS) for (const g of setup.equipped[l.key] || []) ids.add(g.presetId);
	return [...ids];
}

// The server's 400 answers, worded for the page: [pattern, hint].
const SAVE_HINTS = [
	[/version/i, 'The page sent a setup version the server does not take: reload the page.'],
	[/group/i, 'Each list takes at most 4 groups.'],
	[/not published|removed|taken down|mismatch|not found/i, 'A preset or file in the setup is not on the portal any more, or the file belongs to another preset: pick it again.'],
	[/tab|root|category|list/i, 'A file is in a list of another kind (a note preset in a saber list, say): move it to its own list.'],
	[/support/i, 'Saving a setup to the profile is for BeatLeader supporters.'],
	[/ban/i, 'This account can not save setups.'],
];

export function saveHint(message) {
	const hit = SAVE_HINTS.find(([re]) => re.test(String(message || '')));
	return hit ? hit[1] : '';
}
