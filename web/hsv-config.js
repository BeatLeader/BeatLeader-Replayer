// HitScoreVisualizer configs: the model, loading, validation, migration, judgments and the format tokens, ported from
// HitScoreVisualizer 3.7.4 (github.com/ErisApps/HitScoreVisualizer, master 0c13ea1; MIT License, Copyright (c) 2020
// Eris): Models/HsvConfigModel.cs (+ the judgment / segment / display models), Utilities/Json (ColorArrayConverter,
// Vector3Converter, the camelCase contract resolver), Services/ConfigLoader.cs + ConfigMigrator.cs (+ the
// ConfigMigrations), Models/ConfigValidations, Utilities/Extensions (ScoreJudgment, JudgmentExtensions,
// DirectionConversion, ConfigStateExtensions, HiveVersionExtensions) and Utilities/ArrayPicker.cs.
//
// Loading follows Newtonsoft.Json as HSV configures it: property names match case-insensitively, enums by name or number,
// a color only in the shape ColorArrayConverter's regex takes (else transparent black), nulls are ignored. A config whose
// JSON (or a value's type) is broken is Broken, as the mod's TryLoadConfig failing.

// Plugin.Metadata.HVersion: configs made for a newer one are not loaded
export const HSV_VERSION = [3, 7, 4];
const MIGRATIONS = [
	[2, 0, 0],
	[2, 1, 0],
	[2, 2, 3],
	[3, 2, 0],
	[3, 4, 0],
	[3, 6, 0],
];

export const DISPLAY_MODES = ['none', 'format', 'textOnly', 'numeric', 'scoreOnTop', 'directions'];
export const BAD_CUT_TYPES = ['All', 'WrongDirection', 'WrongColor', 'Bomb'];

// Models/ConfigState.cs and ConfigStateExtensions.GetConfigDescription / GetWarningMessage
export const ConfigState = {
	Broken: 'Broken',
	Incompatible: 'Incompatible',
	ValidationFailed: 'ValidationFailed',
	NeedsMigration: 'NeedsMigration',
	Compatible: 'Compatible',
	NewerVersion: 'NewerVersion',
};

const WHITE = [1, 1, 1, 1];

// HsvConfigModel.Default
export function hsvDefaultConfig() {
	return {
		majorVersion: 3,
		minorVersion: 7,
		patchVersion: 4,
		displayMode: 'format',
		doIntermediateUpdates: true,
		assumeMaxPostSwing: false,
		judgments: [
			{threshold: 115, text: '<size=150%><u>%s</u></size>', color: [1, 1, 1, 1]},
			{threshold: 110, text: '%B<size=120%>%C%s</u></size>%A', color: [0, 0.5, 1, 1]},
			{threshold: 105, text: '%B%C%s</u>%A', color: [0, 1, 0, 1]},
			{threshold: 100, text: '%B%C%s</u>%A', color: [1, 1, 0, 1]},
			{threshold: 50, text: '%B<size=80%>%s</size>%A', color: [1, 0, 0, 1], fade: true},
			{threshold: 0, text: '%B<size=80%>%s</size>%A', color: [1, 0, 0, 1]},
		],
		chainHeadJudgments: [
			{threshold: 85, text: '<size=150%><u>%s</u></size>', color: [1, 1, 1, 1]},
			{threshold: 80, text: '%B<size=120%>%C%s</u></size>', color: [0, 0.5, 1, 1]},
			{threshold: 75, text: '%B%C%s</u>', color: [0, 1, 0, 1]},
			{threshold: 70, text: '%B%C%s</u>', color: [1, 1, 0, 1]},
			{threshold: 35, text: '%B<size=80%>%s</size>', color: [1, 0, 0, 1], fade: true},
			{threshold: 0, text: '%B<size=80%>%s</size>', color: [1, 0, 0, 1]},
		],
		chainLinkDisplay: {text: '<alpha=#80><size=80%>%s', color: [1, 1, 1, 1]},
		beforeCutAngleJudgments: [
			{threshold: 70, text: ' + '},
			{threshold: 0, text: '<color=#ff4f4f> - </color>'},
		],
		accuracyJudgments: [
			{threshold: 15, text: '<u>'},
			{threshold: 0, text: ''},
		],
		afterCutAngleJudgments: [
			{threshold: 30, text: ' + '},
			{threshold: 0, text: '<color=#ff4f4f> - </color>'},
		],
		timeDependenceDecimalPrecision: 1,
		timeDependenceDecimalOffset: 2,
		timeDependenceJudgments: [],
		randomizeBadCutDisplays: true,
		randomizeMissDisplays: true,
	};
}

// HsvConfigModel.Vanilla: HSV's imitation of the unmodded flying scores
export function hsvVanillaConfig() {
	return {
		majorVersion: 3,
		minorVersion: 7,
		patchVersion: 4,
		displayMode: 'format',
		doIntermediateUpdates: true,
		assumeMaxPostSwing: false,
		judgments: [
			{threshold: 104, text: '%C%s', color: [1, 1, 1, 1]},
			{threshold: 0, text: '<alpha=#4C>%C%s', color: [1, 1, 1, 1]},
		],
		chainHeadJudgments: [
			{threshold: 77, text: '%C%s', color: [1, 1, 1, 1]},
			{threshold: 0, text: '<alpha=#4C>%C%s', color: [1, 1, 1, 1]},
		],
		chainLinkDisplay: {text: '<u>%s', color: [1, 1, 1, 1]},
		accuracyJudgments: [{threshold: 15, text: '<u>'}],
		timeDependenceDecimalPrecision: 1,
		timeDependenceDecimalOffset: 2,
		randomizeBadCutDisplays: true,
		randomizeMissDisplays: true,
	};
}

// The JS player's look: the number only, coloured by the judgment score / maxScore · 115 reaches
export function masterConfig() {
	return {
		majorVersion: 3,
		minorVersion: 7,
		patchVersion: 4,
		displayMode: 'numeric',
		doIntermediateUpdates: false,
		assumeMaxPostSwing: false,
		judgments: [
			{threshold: 115, text: '<size=200%>%s</size>', color: [1.0, 1.0, 1.0, 1.0]},
			{threshold: 113, text: '<size=200%>%s</size>', color: [0.5215, 0.0, 1.0, 1.0]},
			{threshold: 110, text: '<size=200%>%s</size>', color: [0.0, 0.6392, 1.0, 1.0]},
			{threshold: 106, text: '<size=200%>%s</size>', color: [0.0, 1.0, 0.0, 1.0]},
			{threshold: 100, text: '<size=200%>%s</size>', color: [1.0, 1.0, 0.0, 1.0]},
			{threshold: -1, text: '<size=200%>%s</size>', color: [1.0, 0.0, 0.22, 1.0]},
		],
		chainHeadJudgments: [{threshold: 0, text: '%s', color: [1, 1, 1, 1]}],
	};
}

class LoadError extends Error {}

// Newtonsoft's JSON reader takes // and /* */ comments and a trailing comma before ] or }; JSON.parse takes neither.
function lenientJson(text) {
	let out = '';
	let i = 0;
	let str = false;
	while (i < text.length) {
		const c = text[i];
		if (str) {
			out += c;
			if (c === '\\') {
				out += text[i + 1] || '';
				i += 2;
				continue;
			}
			if (c === '"') str = false;
			i++;
			continue;
		}
		if (c === '"') {
			str = true;
			out += c;
			i++;
		} else if (c === '/' && text[i + 1] === '/') {
			while (i < text.length && text[i] !== '\n') i++;
		} else if (c === '/' && text[i + 1] === '*') {
			const end = text.indexOf('*/', i + 2);
			i = end < 0 ? text.length : end + 2;
		} else if (c === ',' && /^\s*[\]}]/.test(text.slice(i + 1, i + 200).replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\//g, ''))) {
			i++;
		} else {
			out += c;
			i++;
		}
	}
	return out;
}

// Newtonsoft's case-insensitive fallback after an exact match
function prop(obj, name) {
	if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return undefined;
	if (Object.prototype.hasOwnProperty.call(obj, name)) return obj[name];
	const lower = name.toLowerCase();
	for (const k of Object.keys(obj)) if (k.toLowerCase() === lower) return obj[k];
	return undefined;
}

function toInt(v, what, unsigned = false) {
	if (typeof v === 'boolean') throw new LoadError(`${what}: not a number`);
	let n = v;
	if (typeof v === 'string') {
		if (!/^\s*[+-]?\d+\s*$/.test(v)) throw new LoadError(`${what}: "${v}" is not an integer`);
		n = parseInt(v, 10);
	}
	if (typeof n !== 'number' || !Number.isFinite(n)) throw new LoadError(`${what}: not a number`);
	if (!Number.isInteger(n)) throw new LoadError(`${what}: ${n} is not an integer`);
	if (unsigned && n < 0) throw new LoadError(`${what}: ${n} is negative`);
	return n;
}

function toFloat(v, what) {
	if (typeof v === 'boolean') throw new LoadError(`${what}: not a number`);
	const n = typeof v === 'string' ? Number(v) : v;
	if (typeof n !== 'number' || !Number.isFinite(n) || (typeof v === 'string' && v.trim() === '')) throw new LoadError(`${what}: not a number`);
	return n;
}

function toBool(v, what) {
	if (typeof v === 'boolean') return v;
	if (typeof v === 'string' && /^(true|false)$/i.test(v.trim())) return v.trim().toLowerCase() === 'true';
	if (typeof v === 'number' && Number.isInteger(v)) return v !== 0;
	throw new LoadError(`${what}: not a boolean`);
}

function toStr(v, what) {
	if (v === null || v === undefined) return null;
	if (typeof v === 'object') throw new LoadError(`${what}: not a string`);
	return String(v);
}

function toEnum(v, names, what) {
	if (typeof v === 'number' && Number.isInteger(v) && v >= 0 && v < names.length) return names[v];
	if (typeof v === 'string') {
		const t = v.trim();
		const hit = names.find(n => n.toLowerCase() === t.toLowerCase());
		if (hit) return hit;
		if (/^\d+$/.test(t) && +t < names.length) return names[+t];
	}
	throw new LoadError(`${what}: "${v}" is not one of ${names.join(', ')}`);
}

// How Newtonsoft writes a JSON number back out (JValue.ToString): the shortest round-trip form, scientific below 1e-5 and
// from 1e15 on (.NET's "R"), so the converter's regex fails on those, as on negative values.
function netNumberText(n) {
	if (!Number.isFinite(n)) return 'NaN';
	const a = Math.abs(n);
	if (a !== 0 && (a < 1e-5 || a >= 1e15)) return n.toExponential().replace('e', 'E');
	return String(n);
}

const COLOR_REGEX = /\[\s*(\d+(\.?\d+)?)\s*,\s*(\d+(\.?\d+)?)\s*,\s*(\d+(\.?\d+)?)\s*,\s*(\d+(\.?\d+)?)\s*\]/;

// ColorArrayConverter.ReadJson: the token's text matched by the regex; else default(Color) (0, 0, 0, 0)
export function readColor(v) {
	if (v === null || v === undefined) return [0, 0, 0, 0];
	let text;
	if (Array.isArray(v)) {
		text = '[' + v.map(x => (typeof x === 'number' ? netNumberText(x) : JSON.stringify(x))).join(', ') + ']';
	} else if (typeof v === 'object') {
		text = JSON.stringify(v);
	} else {
		text = String(v);
	}
	const m = COLOR_REGEX.exec(text);
	if (!m) return [0, 0, 0, 0];
	return [parseFloat(m[1]), parseFloat(m[3]), parseFloat(m[5]), parseFloat(m[7])];
}

// Vector3Converter: missing members are 0
function readVector(v, what) {
	if (v === null || v === undefined) return null;
	if (typeof v !== 'object' || Array.isArray(v)) throw new LoadError(`${what}: not an object {x, y, z}`);
	return [prop(v, 'x'), prop(v, 'y'), prop(v, 'z')].map((c, i) => (c === undefined || c === null ? 0 : toFloat(c, `${what}.${'xyz'[i]}`)));
}

function readList(v, what, item) {
	if (v === null || v === undefined) return null;
	if (!Array.isArray(v)) throw new LoadError(`${what}: not a list`);
	return v.map((x, i) => item(x, `${what}[${i}]`));
}

function readObject(v, what) {
	if (v === null || v === undefined) return null;
	if (typeof v !== 'object' || Array.isArray(v)) throw new LoadError(`${what}: not an object`);
	return v;
}

function readJudgment(v, what) {
	const o = readObject(v, what);
	if (!o) return null;
	const t = prop(o, 'threshold');
	const fade = prop(o, 'fade');
	return {
		threshold: t === undefined || t === null ? 0 : toInt(t, `${what}.threshold`),
		text: toStr(prop(o, 'text'), `${what}.text`),
		color: readColor(prop(o, 'color')),
		fade: fade === undefined || fade === null ? false : toBool(fade, `${what}.fade`),
	};
}

function readSegment(v, what) {
	const o = readObject(v, what);
	if (!o) return null;
	const t = prop(o, 'threshold');
	return {threshold: t === undefined || t === null ? 0 : toInt(t, `${what}.threshold`), text: toStr(prop(o, 'text'), `${what}.text`)};
}

function readTdSegment(v, what) {
	const o = readObject(v, what);
	if (!o) return null;
	const t = prop(o, 'threshold');
	return {threshold: t === undefined || t === null ? 0 : toFloat(t, `${what}.threshold`), text: toStr(prop(o, 'text'), `${what}.text`)};
}

function readDisplay(v, what, bad) {
	const o = readObject(v, what);
	if (!o) return null;
	const d = {text: toStr(prop(o, 'text'), `${what}.text`), color: readColor(prop(o, 'color'))};
	if (bad) {
		const t = prop(o, 'type');
		d.type = t === undefined || t === null ? 'All' : toEnum(t, BAD_CUT_TYPES, `${what}.type`);
	}
	return d;
}

// JsonConvert.DeserializeObject<HsvConfigModel> with the C# initializers' defaults; throws LoadError where Newtonsoft
// throws.
export function readConfig(json) {
	const o = readObject(json, 'config');
	if (!o) throw new LoadError('the config is not a JSON object');
	const get = (k, f, def) => {
		const v = prop(o, k);
		return v === undefined || v === null ? def : f(v, k);
	};
	const c = {
		majorVersion: get('majorVersion', (v, k) => toInt(v, k, true), 0),
		minorVersion: get('minorVersion', (v, k) => toInt(v, k, true), 0),
		patchVersion: get('patchVersion', (v, k) => toInt(v, k, true), 0),
		displayMode: get('displayMode', (v, k) => toEnum(v, DISPLAY_MODES, k), 'none'),
		useFixedPos: get('useFixedPos', toBool, false),
		fixedPosX: get('fixedPosX', toFloat, 0),
		fixedPosY: get('fixedPosY', toFloat, 0),
		fixedPosZ: get('fixedPosZ', toFloat, 0),
		fixedPosition: get('fixedPosition', readVector, null),
		targetPositionOffset: get('targetPositionOffset', readVector, null),
		doIntermediateUpdates: get('doIntermediateUpdates', toBool, true),
		assumeMaxPostSwing: get('assumeMaxPostSwing', toBool, false),
		judgments: get('judgments', (v, k) => readList(v, k, readJudgment), null),
		chainHeadJudgments: get('chainHeadJudgments', (v, k) => readList(v, k, readJudgment), null),
		chainLinkDisplay: get('chainLinkDisplay', (v, k) => readDisplay(v, k, false), null),
		beforeCutAngleJudgments: get('beforeCutAngleJudgments', (v, k) => readList(v, k, readSegment), null),
		accuracyJudgments: get('accuracyJudgments', (v, k) => readList(v, k, readSegment), null),
		afterCutAngleJudgments: get('afterCutAngleJudgments', (v, k) => readList(v, k, readSegment), null),
		timeDependenceDecimalPrecision: get('timeDependenceDecimalPrecision', toInt, 1),
		timeDependenceDecimalOffset: get('timeDependenceDecimalOffset', toInt, 2),
		timeDependenceJudgments: get('timeDependenceJudgments', (v, k) => readList(v, k, readTdSegment), null),
		randomizeBadCutDisplays: get('randomizeBadCutDisplays', toBool, true),
		badCutDisplays: get('badCutDisplays', (v, k) => readList(v, k, (x, w) => readDisplay(x, w, true)), null),
		randomizeMissDisplays: get('randomizeMissDisplays', toBool, true),
		missDisplays: get('missDisplays', (v, k) => readList(v, k, (x, w) => readDisplay(x, w, false)), null),
	};
	// a null element of a list is kept as null by Newtonsoft; the judging code would then throw: treat as broken
	for (const k of ['judgments', 'chainHeadJudgments', 'beforeCutAngleJudgments', 'accuracyJudgments', 'afterCutAngleJudgments', 'timeDependenceJudgments', 'badCutDisplays', 'missDisplays']) {
		if (c[k] && c[k].some(x => x === null)) throw new LoadError(`${k}: a null entry`);
	}
	return c;
}

// The model back to HSV's JSON (ConfigLoader.SaveConfig: camelCase, nulls left out, the [Obsolete] fixedPos* not written)
export function writeConfig(c) {
	const out = {
		majorVersion: c.majorVersion,
		minorVersion: c.minorVersion,
		patchVersion: c.patchVersion,
		displayMode: c.displayMode === 'none' ? 'None' : c.displayMode.charAt(0).toUpperCase() + c.displayMode.slice(1),
	};
	if (c.fixedPosition) out.fixedPosition = {x: c.fixedPosition[0], y: c.fixedPosition[1], z: c.fixedPosition[2]};
	if (c.targetPositionOffset) out.targetPositionOffset = {x: c.targetPositionOffset[0], y: c.targetPositionOffset[1], z: c.targetPositionOffset[2]};
	out.doIntermediateUpdates = c.doIntermediateUpdates;
	out.assumeMaxPostSwing = c.assumeMaxPostSwing;
	const judgment = j => ({threshold: j.threshold, text: j.text, color: j.color.slice(), fade: j.fade});
	const segment = j => ({threshold: j.threshold, text: j.text});
	out.judgments = (c.judgments || []).map(judgment);
	out.chainHeadJudgments = (c.chainHeadJudgments || []).map(judgment);
	if (c.chainLinkDisplay) out.chainLinkDisplay = {text: c.chainLinkDisplay.text, color: c.chainLinkDisplay.color.slice()};
	if (c.beforeCutAngleJudgments) out.beforeCutAngleJudgments = c.beforeCutAngleJudgments.map(segment);
	if (c.accuracyJudgments) out.accuracyJudgments = c.accuracyJudgments.map(segment);
	if (c.afterCutAngleJudgments) out.afterCutAngleJudgments = c.afterCutAngleJudgments.map(segment);
	out.timeDependenceDecimalPrecision = c.timeDependenceDecimalPrecision;
	out.timeDependenceDecimalOffset = c.timeDependenceDecimalOffset;
	if (c.timeDependenceJudgments) out.timeDependenceJudgments = c.timeDependenceJudgments.map(segment);
	out.randomizeBadCutDisplays = c.randomizeBadCutDisplays;
	if (c.badCutDisplays) out.badCutDisplays = c.badCutDisplays.map(d => ({text: d.text, color: d.color.slice(), type: d.type}));
	out.randomizeMissDisplays = c.randomizeMissDisplays;
	if (c.missDisplays) out.missDisplays = c.missDisplays.map(d => ({text: d.text, color: d.color.slice()}));
	return out;
}

const cmp = (a, b) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
export const versionOf = c => [c.majorVersion, c.minorVersion, c.patchVersion];
export const versionText = v => v.join('.');

// HsvConfigValidation.Validate (empty = valid; the mod logs them as warnings)
export function validate(c) {
	const errors = [];
	const judgments = (list, name) => {
		if (!list) throw new Error(`${name} is missing`);
		if (list.length === 0) {
			errors.push(`${name}: the config contains no judgments; it should specify at least one`);
			return;
		}
		for (let i = 1; i < list.length; i++) {
			if (!(list[i - 1].threshold > list[i].threshold)) {
				errors.push(`${name}: not correctly ordered; they should be ordered from highest to lowest threshold`);
				break;
			}
		}
		if (list[0].fade) errors.push(`${name}: the first judgment cannot have fade set to true`);
		for (let i = 1; i < list.length; i++) {
			if (list[i - 1].threshold === list[i].threshold) {
				errors.push(`${name}: a duplicate threshold (${list[i].threshold})`);
				break;
			}
		}
	};
	const segments = (list, name, same = (a, b) => a === b) => {
		if (!list || list.length <= 1) return;
		for (let i = 1; i < list.length; i++) {
			if (!(list[i - 1].threshold > list[i].threshold)) {
				errors.push(`${name}: not correctly ordered; they should be ordered from highest to lowest threshold`);
				return;
			}
		}
		for (let i = 1; i < list.length; i++) {
			if (same(list[i - 1].threshold, list[i].threshold)) {
				errors.push(`${name}: a duplicate threshold`);
				return;
			}
		}
	};
	judgments(c.judgments, 'judgments');
	judgments(c.chainHeadJudgments, 'chainHeadJudgments');
	segments(c.beforeCutAngleJudgments, 'beforeCutAngleJudgments');
	segments(c.accuracyJudgments, 'accuracyJudgments');
	segments(c.afterCutAngleJudgments, 'afterCutAngleJudgments');
	if (c.timeDependenceDecimalPrecision < 0 || c.timeDependenceDecimalPrecision > 99) errors.push('timeDependencyDecimalPrecision is outside the range 0 to 99');
	if (c.timeDependenceDecimalOffset < 0 || c.timeDependenceDecimalOffset > Math.log10(3.4028234663852886e38)) errors.push('timeDependencyDecimalOffset value is outside the range 0 to 38');
	// Mathf.Approximately
	segments(c.timeDependenceJudgments, 'timeDependenceJudgments', (a, b) => Math.abs(b - a) < Math.max(1e-6 * Math.max(Math.abs(a), Math.abs(b)), 1.1754944e-38 * 8));
	return errors;
}

// ConfigMigrator.GetConfigState
export function configState(c) {
	if (!c) return ConfigState.Broken;
	const v = versionOf(c);
	try {
		if (cmp(v, HSV_VERSION) > 0) return ConfigState.NewerVersion;
		if (cmp(v, MIGRATIONS[0]) < 0) return ConfigState.Incompatible;
		if (cmp(v, MIGRATIONS[MIGRATIONS.length - 1]) < 0) return ConfigState.NeedsMigration;
		return validate(c).length ? ConfigState.ValidationFailed : ConfigState.Compatible;
	} catch (e) {
		return ConfigState.Broken;
	}
}

export function stateDescription(state, c) {
	const v = c ? versionText(versionOf(c)) : '';
	switch (state) {
		case ConfigState.NewerVersion:
			return `Config is too new. Targets version ${v}`;
		case ConfigState.Compatible:
			return `OK - ${v}`;
		case ConfigState.NeedsMigration:
			return `Config made for HSV ${v}. Migration possible.`;
		case ConfigState.ValidationFailed:
			return 'Validation failed, please check the file again.';
		case ConfigState.Incompatible:
			return v === '0.0.0' ? 'Config version is missing or set as 0.0.0' : `Config is too old. Targets version ${v}`;
		default:
			return 'Invalid config. Not selectable...';
	}
}

// ConfigMigrator.MigrateConfig: every migration of a version >= the config's, then the current version
export function migrate(c) {
	const v = versionOf(c);
	const byDesc = list => list.slice().sort((a, b) => b.threshold - a.threshold);
	for (const m of MIGRATIONS) {
		if (cmp(m, v) < 0) continue;
		const key = m.join('.');
		if (key === '2.0.0') {
			const seg = () => [{threshold: 0, text: '%s'}];
			c.beforeCutAngleJudgments = seg();
			c.accuracyJudgments = seg();
			c.afterCutAngleJudgments = seg();
		} else if (key === '2.1.0') {
			c.judgments = (c.judgments || []).filter(j => j.threshold === 110).map(j => ({threshold: 115, text: j.text, color: j.color, fade: j.fade}));
			if (c.accuracyJudgments) c.accuracyJudgments = c.accuracyJudgments.filter(a => a.threshold === 10).map(s => ({threshold: 15, text: s.text}));
		} else if (key === '2.2.3') {
			c.doIntermediateUpdates = true;
		} else if (key === '3.2.0') {
			if (c.useFixedPos) c.fixedPosition = [c.fixedPosX, c.fixedPosY, c.fixedPosZ];
		} else if (key === '3.4.0') {
			if (!c.chainHeadJudgments || c.chainHeadJudgments.length === 0) c.chainHeadJudgments = [{threshold: 0, text: '%s', color: WHITE.slice(), fade: false}];
		} else if (key === '3.6.0') {
			c.judgments = byDesc(c.judgments || []);
			c.chainHeadJudgments = byDesc(c.chainHeadJudgments || []);
			if (c.timeDependenceJudgments) c.timeDependenceJudgments = byDesc(c.timeDependenceJudgments);
		}
	}
	[c.majorVersion, c.minorVersion, c.patchVersion] = HSV_VERSION;
	return c;
}

// ConfigLoader.GetConfigInfo + TrySelectConfig: a config that needs migration is migrated (as selecting it in the mod
// does) and then has to validate.
export function loadConfig(text) {
	let json;
	try {
		json = typeof text === 'string' ? JSON.parse(lenientJson(text)) : text;
	} catch (e) {
		return {config: null, state: ConfigState.Broken, error: `not valid JSON: ${e.message}`, warnings: [], migrated: false, usable: false};
	}
	let config;
	try {
		config = readConfig(json);
	} catch (e) {
		return {config: null, state: ConfigState.Broken, error: e.message, warnings: [], migrated: false, usable: false};
	}
	let state = configState(config);
	let migrated = false;
	let from = null;
	if (state === ConfigState.NeedsMigration) {
		from = versionText(versionOf(config));
		try {
			migrate(config);
			migrated = true;
			state = configState(config);
		} catch (e) {
			state = ConfigState.Broken;
		}
	}
	let warnings = [];
	try {
		warnings = validate(config);
	} catch (e) {
		warnings = [e.message];
	}
	return {config, state, error: null, warnings, migrated, from, usable: state === ConfigState.Compatible};
}

const DEFAULT_JUDGMENT = {threshold: 0, text: '%s', color: WHITE, fade: false};
const DEFAULT_CHAIN_LINK = {text: '<u>20</u>', color: WHITE};

const inverseLerp = (a, b, v) => (a !== b ? Math.min(1, Math.max(0, (v - a) / (b - a))) : 0);

function pickJudgment(list, total) {
	let judgment = DEFAULT_JUDGMENT;
	let fade = DEFAULT_JUDGMENT;
	for (let i = 0; i < list.length; i++) {
		if (list[i].threshold > total) continue;
		judgment = list[i];
		if (i > 0) fade = list[i - 1];
		break;
	}
	const color = judgment.fade
		? judgment.color.map((c, k) => c + (fade.color[k] - c) * inverseLerp(judgment.threshold, fade.threshold, total))
		: judgment.color;
	return {judgment, color};
}

function judgeSegment(list, score) {
	if (!list) return '';
	for (const j of list) if (score >= j.threshold) return j.text ?? '';
	return '';
}

// .NET's "N<p>" (invariant culture)
function formatN(v, p) {
	const digits = Math.max(0, Math.min(100, p));
	if (!Number.isFinite(v)) return v > 0 ? '∞' : v < 0 ? '-∞' : 'NaN';
	return v.toLocaleString('en-US', {minimumFractionDigits: digits, maximumFractionDigits: digits, useGrouping: true});
}

function tdText(td, config) {
	return formatN(Math.fround(td * Math.fround(Math.pow(10, config.timeDependenceDecimalOffset))), config.timeDependenceDecimalPrecision);
}

function formatTdSegment(text, td, config) {
	return formatTokens(text, s => (s === 't' ? tdText(td, config) : s === '%' ? '%' : s === 'n' ? '\n' : null));
}

function judgeTdSegment(list, td, config) {
	if (!list) return '';
	for (const j of list) if (td >= j.threshold) return j.text != null ? formatTdSegment(j.text, td, config) : '';
	return '';
}

// The '%' token loop of FormatJudgmentText / FormatTimeDependenceSegment: a null replacement keeps "%<specifier>"; a
// trailing '%' reads a space.
function formatTokens(text, token) {
	let out = '';
	let rest = text;
	let i = rest.indexOf('%');
	while (i !== -1) {
		out += rest.slice(0, i);
		if (rest.length === i + 1) rest += ' ';
		const s = rest[i + 1];
		const r = token(s);
		out += r === null || r === undefined ? '%' + s : r;
		rest = rest.slice(i + 2);
		i = rest.indexOf('%');
	}
	return out + rest;
}

// DirectionConversion.CalculateOffDirection: the arrow from the cut line toward the note's center line
const SQ = Math.sqrt(2) / 2;
const NORMALS = [
	['Down', [0, -1, 0]],
	['DownLeft', [-SQ, -SQ, 0]],
	['Left', [-1, 0, 0]],
	['UpLeft', [-SQ, SQ, 0]],
];
const DIRECTIONS = ['Up', 'UpRight', 'Right', 'DownRight', 'Down', 'DownLeft', 'Left', 'UpLeft'];
const ARROWS = {Up: '↑', UpRight: '↗', Right: '→', DownRight: '↘', Down: '↓', DownLeft: '↙', Left: '←', UpLeft: '↖'};
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

export function offDirection(cutNormal, notePosition, cutPoint) {
	let best = -Infinity;
	let dir = null;
	for (const [d, n] of NORMALS) {
		const v = Math.abs(dot(cutNormal, n));
		if (!(v > best)) continue;
		best = v;
		dir = d;
	}
	if (!dir) return '';
	const toNote = [notePosition[0] - cutPoint[0], notePosition[1] - cutPoint[1], notePosition[2] - cutPoint[2]];
	const k = DIRECTIONS.indexOf(dir);
	const n = NORMALS.find(x => x[0] === dir)[1];
	const out = dot(n, toNote) > 0 ? dir : k < 4 ? DIRECTIONS[k + 4] : DIRECTIONS[k - 4];
	return ARROWS[out] || '';
}

// FormatJudgmentText
function formatJudgment(config, text, d) {
	const td = Math.abs(d.cutNormal[2]);
	return formatTokens(text, s => {
		switch (s) {
			case 'b':
				return String(d.before);
			case 'c':
				return String(d.center);
			case 'a':
				return String(d.after);
			case 't':
				return tdText(td, config);
			case 'B':
				return judgeSegment(config.beforeCutAngleJudgments, d.before);
			case 'C':
				return judgeSegment(config.accuracyJudgments, d.center);
			case 'A':
				return judgeSegment(config.afterCutAngleJudgments, d.after);
			case 'T':
				return judgeTdSegment(config.timeDependenceJudgments, td, config);
			case 'd':
				return offDirection(d.cutNormal, d.notePosition, d.cutPoint);
			case 's':
				return String(d.total);
			case 'p':
				return d.max > 0 || d.total !== 0 ? String(Math.round((d.total / d.max) * 100)) : 'NaN';
			case '%':
				return '%';
			case 'n':
				return '\n';
			default:
				return null;
		}
	});
}

function formatByMode(config, text, d) {
	switch (config.displayMode) {
		case 'format':
			return formatJudgment(config, text, d);
		case 'textOnly':
			return text;
		case 'numeric':
			return String(d.total);
		case 'scoreOnTop':
			return `${d.total}\n${text}\n`;
		case 'directions':
			return `${text}\n${offDirection(d.cutNormal, d.notePosition, d.cutPoint)}\n`;
		default:
			return `${text}\n${d.total}\n`;
	}
}

// ScoreJudgment.Judge. d: {gameplay: 'normal' | 'chainHead' | 'chainLink' | other, before, center, after, total, max,
// cutNormal, notePosition, cutPoint}
export function judge(config, d) {
	if (d.gameplay === 'normal' || d.gameplay === 'chainHead') {
		const {judgment, color} = pickJudgment((d.gameplay === 'normal' ? config.judgments : config.chainHeadJudgments) || [], d.total);
		return {text: formatByMode(config, judgment.text ?? '', d), color};
	}
	if (d.gameplay === 'chainLink') {
		const link = config.chainLinkDisplay || DEFAULT_CHAIN_LINK;
		return {text: formatByMode(config, link.text ?? '', d), color: link.color};
	}
	return {text: '', color: WHITE};
}

// BadNoteCutEffectSpawnerPatch / MissedNoteEffectSpawnerPatch with ArrayPicker; null = the game's own sprite.
// `ordinal`: earlier effects from the same picker (TryGetNext cycles); `random`: a stable 0..1 (TryGetRandom).
export function pickDisplay(config, kind, saberTypeOk, ordinal, random) {
	let list;
	if (kind === 'miss') {
		list = config.missDisplays || [];
	} else {
		const bad = config.badCutDisplays || [];
		const want = kind === 'bomb' ? 'Bomb' : saberTypeOk ? 'WrongDirection' : 'WrongColor';
		list = bad.filter(x => x.type === want || x.type === 'All');
	}
	if (!list.length) return null;
	const randomize = kind === 'miss' ? config.randomizeMissDisplays : config.randomizeBadCutDisplays;
	return randomize ? list[Math.min(list.length - 1, Math.floor(random * list.length))] : list[ordinal % list.length];
}

export function pickerKey(kind, saberTypeOk) {
	return kind === 'miss' ? 'miss' : kind === 'bomb' ? 'bomb' : saberTypeOk ? 'wrongDirection' : 'wrongColor';
}
