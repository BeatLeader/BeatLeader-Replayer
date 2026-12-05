// Players own replay state; views are inexpensive camera placements referring to those players.
import {validateSettings, validateSource, validateTransport} from './embed.js';

const object = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);
const own = (value, key) => Object.prototype.hasOwnProperty.call(value, key);
const text = (value, name) => {
	if (typeof value !== 'string' || !value.trim() || value.length > 128)
		throw new Error(`${name} must be a nonempty string, at most 128 characters`);
	return value;
};
const number = (value, name, min, max) => {
	if (!Number.isFinite(value) || value < min || value > max) throw new Error(`${name} must be ${min}..${max}`);
	return value;
};
const keys = (value, allowed, name) => {
	if (!object(value)) throw new Error(`${name} must be an object`);
	for (const key of Object.keys(value)) if (!allowed.includes(key)) throw new Error(`unknown ${name} field ${key}`);
};
// TournamentAssistant's counts when a live stream was joined mid-song (compositor.js adds them to what it sees).
export const SCORE_BASE = ['songPosition', 'notesMissed', 'badCuts', 'bombHits', 'wallHits', 'maxCombo'];

function unique(items, name) {
	if (new Set(items.map((p) => p.id)).size !== items.length) throw new Error(`duplicate ${name} id`);
}

export function validateCompositor(value, base) {
	keys(value, ['players', 'views', 'layout', 'focus', 'audio', 'settings', 'transport', 'showNames', 'scores', 'enabled'], 'compositor');
	const out = {...value};
	for (const key of ['enabled', 'showNames'])
		if (own(out, key) && typeof out[key] !== 'boolean') throw new Error(`${key} must be a boolean`);
	if (own(out, 'settings')) out.settings = validateSettings(out.settings);
	if (own(out, 'transport')) out.transport = validateTransport(out.transport);
	if (own(out, 'players')) {
		if (!Array.isArray(out.players) || out.players.length > 8) throw new Error('compositor.players must be an array of at most 8 players');
		out.players = out.players.map((p) => {
			keys(p, ['id', 'source', 'name', 'avatarUrl', 'color', 'offsetSeconds', 'settings', 'side', 'platformIds', 'scoreBase'], 'player');
			const player = {...p, id: text(p.id, 'player.id')};
			if (own(p, 'source')) player.source = validateSource(p.source, base);
			if (player.source && !['tarf', 'link', 'files', 'score', 'preview', 'taLive', 'live'].includes(player.source.kind))
				throw new Error('unsupported compositor source');
			if (own(p, 'settings')) player.settings = validateSettings(p.settings);
			if (own(p, 'platformIds') && (!Array.isArray(p.platformIds) || p.platformIds.some((id) => typeof id !== 'string')))
				throw new Error('platformIds must be an array of strings');
			if (own(p, 'side')) number(p.side, 'side', 0, 7);
			if (own(p, 'offsetSeconds')) number(p.offsetSeconds, 'offsetSeconds', -86400, 86400);
			for (const key of ['name', 'avatarUrl', 'color'])
				if (own(p, key) && typeof p[key] !== 'string') throw new Error(`${key} must be a string`);
			if (own(p, 'scoreBase')) {
				keys(p.scoreBase, SCORE_BASE, 'scoreBase');
				for (const key of Object.keys(p.scoreBase)) number(p.scoreBase[key], `scoreBase.${key}`, 0, 1e9);
			}
			return player;
		});
		unique(out.players, 'player');
	}
	if (own(out, 'views')) {
		if (!Array.isArray(out.views) || out.views.length > 16) throw new Error('compositor.views must be an array of at most 16 perspectives');
		out.views = out.views.map((v) => {
			keys(v, ['id', 'player', 'rect', 'visible', 'camera', 'renderScale', 'waitingText', 'background', 'textColor'], 'view');
			const view = {...v, id: text(v.id, 'view.id'), player: text(v.player, 'view.player')};
			if (own(v, 'visible') && typeof v.visible !== 'boolean') throw new Error('view.visible must be a boolean');
			if (own(v, 'renderScale')) number(v.renderScale, 'renderScale', 0.1, 2);
			if (own(v, 'waitingText') && (typeof v.waitingText !== 'string' || v.waitingText.length > 200)) throw new Error('view.waitingText must be a string, at most 200 characters');
			for (const key of ['background', 'textColor'])
				if (own(v, key) && (typeof v[key] !== 'string' || (typeof CSS !== 'undefined' && !CSS.supports('color', v[key])))) throw new Error(`view.${key} must be a CSS colour`);
			if (own(v, 'rect')) {
				if (!Array.isArray(v.rect) || v.rect.length !== 4)
					throw new Error('rect must be [x, y, width, height] in normalized canvas coordinates');
				v.rect.forEach((n, i) => number(n, `rect[${i}]`, 0, 1));
				if (!(v.rect[2] > 0 && v.rect[3] > 0)) throw new Error('rect dimensions must be positive');
				if (v.rect[0] + v.rect[2] > 1.000001 || v.rect[1] + v.rect[3] > 1.000001) throw new Error('rect must fit inside the canvas');
			}
			if (own(v, 'camera')) {
				keys(v.camera, ['mode', 'px', 'py', 'pz', 'rx', 'ry', 'fov'], 'camera');
				if (!['pov', 'raw', 'free'].includes(v.camera.mode)) throw new Error('camera.mode must be pov, raw or free');
				for (const key of ['px', 'py', 'pz', 'rx', 'ry']) if (own(v.camera, key)) number(v.camera[key], `camera.${key}`, -10000, 10000);
				if (own(v.camera, 'fov')) number(v.camera.fov, 'camera.fov', 10, 150);
			}
			return view;
		});
		unique(out.views, 'view');
	}
	if (own(out, 'layout') && !['auto', 'grid', 'row', 'column', 'rows', 'columns'].includes(out.layout))
		throw new Error('layout must be auto, grid, row, column, rows or columns');
	for (const key of ['focus', 'audio']) if (own(out, key) && out[key] !== null) text(out[key], key);
	if (own(out, 'scores')) {
		keys(out.scores, ['rateHz'], 'scores');
		number(out.scores.rateHz, 'scores.rateHz', 0, 60);
	}
	return out;
}

// Layout is deterministic and independent of browser pixel rounding. Explicit rectangles override the grid.
export function placements(views, layout = 'auto', focus = null, players = [], aspect = 16 / 9) {
	const visible = views.filter((v) => v.visible !== false && (!focus || v.id === focus));
	if (focus) return visible.map((v) => ({...v, rect: [0, 0, 1, 1]}));
	const fill = (items, region, mode) => {
		let columns = mode === 'column' ? 1 : mode === 'row' ? items.length : Math.ceil(Math.sqrt(items.length));
		if (mode === 'fit') {
			let best = -1;
			for (let n = 1; n <= items.length; n++) {
				const w = (region[2] * aspect) / n,
					h = region[3] / Math.ceil(items.length / n);
				const area = Math.min(w, (h * 16) / 9) ** 2;
				if (area > best) {
					best = area;
					columns = n;
				}
			}
		}
		const rows = Math.ceil(items.length / (columns || 1));
		return items.map((v, i) => ({
			...v,
			rect: v.rect || [
				region[0] + ((i % columns) / columns) * region[2],
				region[1] + (Math.floor(i / columns) / rows) * region[3],
				region[2] / columns,
				region[3] / rows
			]
		}));
	};
	const sides = [...new Set(visible.map((v) => players.find((p) => p.id === v.player)?.side ?? 0))].sort((a, b) => a - b);
	if (sides.length > 1 && ['auto', 'rows', 'columns'].includes(layout)) {
		const groups = sides.map((side) => visible.filter((v) => (players.find((p) => p.id === v.player)?.side ?? 0) === side));
		const rows = layout === 'rows' || (layout === 'auto' && groups.every((g) => g.length === 3));
		return groups.flatMap((group, i) =>
			fill(group, rows ? [0, i / groups.length, 1, 1 / groups.length] : [i / groups.length, 0, 1 / groups.length, 1], 'fit')
		);
	}
	return fill(visible, [0, 0, 1, 1], layout === 'columns' ? 'row' : layout === 'rows' ? 'column' : layout);
}

const MODIFIER_SPEEDS = {SS: 0.85, FS: 1.2, SF: 1.5};
// The single viewer's rule (ui.js setReplaySpeed): the recorded practice speed, else the SS / FS / SF modifier's, else 1.
export function replaySpeed(info) {
	if (info?.speed > 0.0001) return info.speed;
	const modifiers = String(info?.modifiers || '').split(',');
	let speed = 1;
	for (const [name, value] of Object.entries(MODIFIER_SPEEDS)) if (modifiers.includes(name)) speed = value;
	return speed;
}

const WAITING = ['connecting', 'reconnecting', 'waiting'];
export function streaming(p) {
	return !!(p.ready && p.live && !p.live.ended && !WAITING.includes(p.live.status));
}
// For the ready players on the owner's live map, in compositor time: the slowest streaming edge holds the clock; an ended
// stream only bounds the end it plays to.
export function liveBounds(entries) {
	const active = entries.filter(streaming);
	const done = entries.filter((p) => p.live.ended && Number.isFinite(p.live.edge));
	return {
		active,
		edge: active.length ? Math.min(...active.map((p) => (p.live.edge ?? 0) - p.offset)) : null,
		delay: Math.max(0, ...active.map((p) => p.live.delay)),
		end: done.length ? Math.max(...done.map((p) => p.live.edge - p.offset)) : null
	};
}
// Without a configured audio owner: the first usable player. All live: the owner is kept while it is loaded and a player
// streams its map, or while nobody streams; else the first streaming player takes over.
export function autoOwner(usable, current, mapOf) {
	if (!usable.every((p) => p.live)) return usable[0];
	const active = usable.filter(streaming);
	const kept = usable.includes(current) ? current : null;
	if (!active.length) return kept || usable[0] || null;
	return kept?.ready && active.some((p) => mapOf(p) === mapOf(kept)) ? kept : active[0];
}

// Existing ChroViewer packets remain accepted on the compositor entry point. New clients should use replayx:*.
export function legacyCompositor(message, base) {
	if (message.version !== 1) throw new Error('unsupported compositor message version');
	if (message.type === 'beatkhana:replay-compositor-transport')
		return {transport: validateTransport({playing: message.playing, time: message.time, rate: message.rate})};
	if (!['beatkhana:replay-compositor-config', 'beatkhana:multiview-config'].includes(message.type)) return null;
	const live = message.type === 'beatkhana:multiview-config';
	const players = (message.players || []).map((p) => ({
		id: p.id,
		name: p.name || p.id,
		avatarUrl: p.avatarUrl,
		color: p.color,
		offsetSeconds: p.offsetSeconds || 0,
		side: p.side || 0,
		platformIds: p.platformIds || [],
		source: live ? {kind: 'taLive', playerId: String(p.playerId)} : {kind: 'tarf', path: p.tarfPath},
		settings: legacySettings(p.settings || {}, p)
	}));
	for (const p of players) for (const key of ['avatarUrl', 'color']) if (p[key] === undefined) delete p[key];
	const views = (message.players || []).map((p) => ({
		id: p.id,
		player: p.id,
		visible: p.visible !== false,
		...(live ? {rect: [p.x, p.y, p.width, p.height]} : {})
	}));
	const config = {players, views, showNames: message.showNames !== false};
	if (message.focus !== undefined) config.focus = message.focus;
	if (message.audio !== undefined) config.audio = message.audio;
	else if (live) {
		const audible = (message.players || []).find((p) => p.visible !== false && p.masterVolume > 0);
		config.audio = audible?.id || null;
		if (audible) config.transport = {volume: audible.masterVolume, hitsoundVolume: audible.hitsoundVolume || 0};
	}
	if (['auto', 'grid', 'row', 'column', 'rows', 'columns'].includes(message.layout)) config.layout = message.layout;
	if (message.scores) config.scores = message.scores;
	if (message.volume !== undefined) config.transport = {volume: message.volume};
	if (message.hitsoundVolume !== undefined) config.transport = {...config.transport, hitsoundVolume: message.hitsoundVolume};
	return {compositor: validateCompositor(config, base)};
}

function legacySettings(values, player) {
	const settings = {};
	for (const [key, value] of Object.entries(values)) {
		try {
			Object.assign(settings, validateSettings({[key]: value}));
		} catch (e) {
			/* ChroViewer-only controls have no ReplayX equivalent. */
		}
	}
	if (player.lights) settings.environmentEffects = {full: 'all', static: 'off', none: 'none'}[player.lights] || 'all';
	if (player.backgroundColor) settings.backgroundColor = player.backgroundColor;
	if (player.hidePlatform !== undefined) settings.envParts = player.hidePlatform ? ['PlayersPlace'] : [];
	return settings;
}
