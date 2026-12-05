// The best BeatLeader score of a preview's map, for previews and map pools that play its replay (`replay: 'beatleader'`).

import {getApiUrl, net, replaceCdnUrl} from './net.js';

// BeatLeader's CDN has lost some replays; the best of this many scores with a file plays
const CANDIDATES = 5;

const cache = new Map();

async function getJson(url) {
	const r = await fetch(net(url));
	if (r.status === 404) return null;
	if (!r.ok) throw new Error(`${r.status}`);
	return r.json();
}

async function lookup({key, hash, leaderboard}, difficulty, mode) {
	let id = leaderboard || null;
	if (!id) {
		if (!hash && key) hash = (await getJson(`https://api.beatsaver.com/maps/id/${encodeURIComponent(key)}`))?.versions?.[0]?.hash;
		if (!hash) return null;
		// BeatLeader's leaderboard needs a difficulty: without one, Expert+ Standard
		const path = [hash, difficulty || 'ExpertPlus', mode || 'Standard'].map(encodeURIComponent).join('/');
		id = (await getJson(`${getApiUrl()}/leaderboard/${path}`))?.id;
	}
	if (!id) return null;
	const scores = (await getJson(`${getApiUrl()}/leaderboard/${encodeURIComponent(id)}?page=1&count=${CANDIDATES}`))?.scores || [];
	for (const score of scores) if (score?.id && (await replayExists(score.id))) return String(score.id);
	return null;
}

async function replayExists(scoreId) {
	const replay = (await getJson(`${getApiUrl()}/score/${encodeURIComponent(scoreId)}`).catch(() => null))?.replay;
	if (!replay) return false;
	const r = await fetch(net(replaceCdnUrl(replay)), {headers: {Range: 'bytes=0-0'}}).catch(() => null);
	return !!r?.ok;
}

// null: the map has no BeatLeader leaderboard or no replay among its best scores. Lookups are kept for the page's life.
export function topScoreId(source, difficulty, mode) {
	const key = JSON.stringify([source, difficulty || null, mode || null]);
	if (!cache.has(key)) {
		const promise = lookup(source, difficulty, mode);
		cache.set(key, promise);
		promise.catch(() => cache.delete(key));
	}
	return cache.get(key);
}
