// HitScoreVisualizer configs (HitScoreVisualizer by Eris, MIT, github.com/ErisApps/HitScoreVisualizer): loading,
// validation, migration, judgments and the miss / bad-cut displays run in the engine package (crates/bsr-web hsv.rs over
// crates/bsr-shell-hud's hsv), so every call comes after its wasm is initialized (early.ts `wasm`). A config is the
// page's model of it, a plain object to read, with the engine's copy kept beside it; other values cross as JSON.
import {hsv_builtin_config, hsv_builtin_json, hsv_lenient_json, hsv_load, hsv_read_color, hsv_state_description, type HsvConfig as EngineConfig} from './pkg/bsr_web.js';

export const ConfigState = {
	Broken: 'Broken',
	Incompatible: 'Incompatible',
	ValidationFailed: 'ValidationFailed',
	NeedsMigration: 'NeedsMigration',
	Compatible: 'Compatible',
	NewerVersion: 'NewerVersion',
} as const;
export type ConfigStateName = (typeof ConfigState)[keyof typeof ConfigState];
export const BAD_CUT_TYPES = ['All', 'WrongDirection', 'WrongColor', 'Bomb'];
// HsvConfig.judge's gameplay indexes
const GAMEPLAYS = ['normal', 'chainHead', 'chainLink', 'bomb'];

export type Rgba = [number, number, number, number];

export interface HsvJudgment {
	threshold: number;
	text: string | null;
	color: number[];
	fade: boolean;
}

export interface HsvSegment {
	threshold: number;
	text: string | null;
}

export interface HsvDisplay {
	text: string | null;
	color: number[];
	type?: string;
}

// The page's model of a config (hsv.rs model_json)
export interface HsvConfig {
	majorVersion: number;
	minorVersion: number;
	patchVersion: number;
	displayMode: string;
	useFixedPos: boolean;
	fixedPosX: number;
	fixedPosY: number;
	fixedPosZ: number;
	fixedPosition: number[] | null;
	targetPositionOffset: number[] | null;
	doIntermediateUpdates: boolean;
	assumeMaxPostSwing: boolean;
	judgments: HsvJudgment[] | null;
	chainHeadJudgments: HsvJudgment[] | null;
	chainLinkDisplay: HsvDisplay | null;
	beforeCutAngleJudgments: HsvSegment[] | null;
	accuracyJudgments: HsvSegment[] | null;
	afterCutAngleJudgments: HsvSegment[] | null;
	timeDependenceDecimalPrecision: number;
	timeDependenceDecimalOffset: number;
	timeDependenceJudgments: HsvSegment[] | null;
	randomizeBadCutDisplays: boolean;
	badCutDisplays: HsvDisplay[] | null;
	randomizeMissDisplays: boolean;
	missDisplays: HsvDisplay[] | null;
}

// loadConfig's answer (hsv.rs answer_json); `from` only without an error
export interface Loaded {
	config: HsvConfig | null;
	state: ConfigStateName;
	error: string | null;
	warnings: string[];
	migrated: boolean;
	from?: string | null;
	usable: boolean;
}

export interface Judgment {
	text: string;
	color: Rgba;
}

export interface CutDetails {
	gameplay: string;
	before: number;
	center: number;
	after: number;
	total: number;
	max: number;
	cutNormal: ArrayLike<number>;
	notePosition: ArrayLike<number>;
	cutPoint: ArrayLike<number>;
}

// JSON lacks undefined, NaN, ±Infinity and -0: they cross as '\u0000<value>' texts the engine reads back
const beyondJson = (x: unknown) => x === undefined || (typeof x === 'number' && (!Number.isFinite(x) || Object.is(x, -0)));
const toEngine = (v: unknown) => JSON.stringify(v, (k, x) => (beyondJson(x) ? `\u0000${Object.is(x, -0) ? '-0' : x}` : x)) ?? 'null';

const fourOf = (a: ArrayLike<number>): Rgba => [a[0], a[1], a[2], a[3]];

// model -> {engine: its HsvConfig, judged: judge's answers by their cut's hash}
const engineConfigs = new WeakMap<HsvConfig, {engine: EngineConfig; judged: Map<number, {values: number[]; judgment: Judgment}>}>();

function modelOf(engine: EngineConfig | undefined): HsvConfig | null {
	if (!engine) return null;
	const model: HsvConfig = JSON.parse(engine.model());
	engineConfigs.set(model, {engine, judged: new Map()});
	return model;
}

function engineOf(config: HsvConfig) {
	const entry = engineConfigs.get(config);
	if (!entry) throw new Error('not a config of loadConfig');
	return entry;
}

// The engine's HsvConfig of a config (the hit scores' look plays it).
export const engineConfig = (config: HsvConfig): EngineConfig => engineOf(config).engine;

// The model of a config the engine loaded itself (hit-score-configs.svelte.ts's hsv_playing).
export const adoptConfig = (engine: EngineConfig): HsvConfig => modelOf(engine)!;

// A text is read as Newtonsoft reads it; one JSON.parse refuses is Broken with the browser's message.
export function loadConfig(text: unknown): Loaded {
	let json = text;
	if (typeof text === 'string') {
		try {
			json = JSON.parse(hsv_lenient_json(text));
		} catch (e) {
			return {config: null, state: ConfigState.Broken, error: `not valid JSON: ${(e as Error).message}`, warnings: [], migrated: false, usable: false};
		}
	}
	const loaded = hsv_load(toEngine(json));
	const r: Loaded = JSON.parse(loaded.answer());
	r.config = modelOf(loaded.take_config());
	loaded.free();
	return r;
}

// HSV's JSON of a config
export const writeConfig = (config: HsvConfig): Record<string, unknown> => JSON.parse(engineOf(config).engine.write());

// A built-in look's JSON ('master', 'hsv-default', 'hsv-vanilla'), null for 'game'.
export function builtinJson(id: string): Record<string, unknown> | null {
	const json = hsv_builtin_json(id);
	return json === undefined ? null : JSON.parse(json);
}
export const hsvDefaultConfig = () => modelOf(hsv_builtin_config('hsv-default'));
export const hsvVanillaConfig = () => modelOf(hsv_builtin_config('hsv-vanilla'));
export const masterConfig = () => modelOf(hsv_builtin_config('master'));

export const readColor = (v: unknown): Rgba => fourOf(hsv_read_color(toEngine(v)));

export const stateDescription = (state: string, config: HsvConfig | null | undefined): string => hsv_state_description(state, config ? [config.majorVersion, config.minorVersion, config.patchVersion] : undefined);

// A flying score is judged on every frame it shows: an answer is kept by its cut's bits (the same object again).
const JUDGED_LIMIT = 512;
const cut = new Float64Array(15);
const cutWords = new Int32Array(cut.buffer);

function sameCut(values: number[]) {
	for (let i = 0; i < values.length; i++) if (!Object.is(values[i], cut[i])) return false;
	return true;
}

// d.gameplay: 'normal' | 'chainHead' | 'chainLink' | other
export function judge(config: HsvConfig, d: CutDetails): Judgment {
	const {engine, judged} = engineOf(config);
	const n = d.cutNormal;
	const p = d.notePosition;
	const c = d.cutPoint;
	const values = [d.before, d.center, d.after, d.total, d.max, n[0], n[1], n[2], p[0], p[1], p[2], c[0], c[1], c[2], GAMEPLAYS.indexOf(d.gameplay)];
	for (let i = 0; i < values.length; i++) cut[i] = values[i];
	let hash = 0;
	for (let i = 0; i < cutWords.length; i++) hash = Math.imul(hash ^ cutWords[i], 16777619);
	const known = judged.get(hash);
	if (known && sameCut(known.values)) return known.judgment;
	const text = engine.judge(cut[14], cut[0], cut[1], cut[2], cut[3], cut[4], cut[5], cut[6], cut[7], cut[8], cut[9], cut[10], cut[11], cut[12], cut[13]);
	const judgment: Judgment = {text, color: [engine.judged_color(0), engine.judged_color(1), engine.judged_color(2), engine.judged_color(3)]};
	if (judged.size >= JUDGED_LIMIT) judged.clear();
	judged.set(hash, {values, judgment});
	return judgment;
}

// The display of a miss / bad cut / bomb hit, null for the game's own sprite. `ordinal`: earlier effects from the same
// picker; `random`: a stable 0..1.
export function pickDisplay(config: HsvConfig, kind: string, saberTypeOk: boolean, ordinal: number, random: number): HsvDisplay | null {
	const i = engineOf(config).engine.pick_display(kind, saberTypeOk, ordinal, random);
	return i === undefined ? null : (kind === 'miss' ? config.missDisplays : config.badCutDisplays)![i];
}
