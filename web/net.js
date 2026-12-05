// Network helpers. On a localhost page BeatLeader / BeatSaver requests go through the dev server's read-only proxy
// (/proxy/<host>/<path>): the BeatLeader API sends no CORS headers to other origins.

import {SERVER_PROXY} from './runtime.js';

const LOCAL = SERVER_PROXY || /^(localhost|127\.0\.0\.1|\[::1\])$/.test(location.hostname);
const PROXIED_HOSTS = /(^|\.)(beatleader\.(com|xyz|net|pro)|beatsaver\.com|totalbs\.dev)$/;

export function getApiUrl() {
	if (location.host.includes('beatleader.net')) {
		return 'https://api.beatleader.net';
	} else if (location.host.includes('beatleader.xyz')) {
		return 'https://api.beatleader.xyz';
	}
	return 'https://api.beatleader.com';
}

export function replaceCdnUrl(url) {
	if (location.host.includes('beatleader.net')) {
		return url.replace('beatleader.xyz', 'beatleader.net');
	} else if (location.host.includes('beatleader.com')) {
		return url.replace('beatleader.xyz', 'beatleader.com');
	}
	return url;
}

// Discord attachments through BeatLeader's mirror, API links to this host's API.
export function normalizeLink(file) {
	file = file.replace('https://cdn.discordapp.com/attachments/', 'https://discord.beatleader.pro/');
	file = file.replace('https://api.beatleader.com', getApiUrl());
	file = file.replace('https://api.beatleader.xyz', getApiUrl());
	return file.replace('https://api.beatleader.net', getApiUrl());
}

// Game-derived data files by their content-hashed names (data.js): BeatLeader's CDN when deployed, the dev server's
// /data/ route on localhost.
const DATA_CDN = 'https://cdn.envs.beatleader.com/';

export function dataUrl(name) {
	return (LOCAL ? 'data/' : DATA_CDN) + name;
}

export function net(url) {
	if (!LOCAL) return url;
	let u;
	try {
		u = new URL(url, location.href);
	} catch (e) {
		return url;
	}
	if (u.origin === location.origin || u.protocol !== 'https:' || !PROXIED_HOSTS.test(u.hostname)) return url;
	return `/proxy/${u.hostname}${u.pathname}${u.search}`;
}

// Vivify's bundle repository (Vivify Config.BundleRepository): GET <repository><crc> (the Info.dat `_assetBundle` CRC,
// decimal) -> {downloadUrl}. It sends no CORS headers. BeatLeader's map mirror keeps the bundles a mirrored map's zip
// lacks as <crc>.vivify (decimal, unpadded, ACAO *); a miss is a 404.
const VIVIFY_REPOSITORY = 'https://repo.totalbs.dev/api/v1/bundles/';
const VIVIFY_MIRROR = 'https://cdn.maps.beatleader.com/vivify/';

// null when the mirror has none
export async function vivifyMirrorBundle(crc, signal) {
	const r = await fetch(`${VIVIFY_MIRROR}${crc}.vivify`, {signal});
	return r.ok ? new Uint8Array(await r.arrayBuffer()) : null;
}

// Localhost only (through the dev proxy): a deployed page's request would fail on CORS. null when it has none.
export async function vivifyRepoBundle(crc, signal) {
	if (!LOCAL) return null;
	const info = await (await fetchOk(VIVIFY_REPOSITORY + crc, {signal})).json();
	if (!info || !info.downloadUrl) return null;
	return new Uint8Array(await (await fetchOk(info.downloadUrl, {signal})).arrayBuffer());
}

export async function fetchOk(url, options) {
	const response = await fetch(net(url), options);
	if (!response.ok) throw new Error(`${response.status} ${url}`);
	return response;
}

// With BeatLeader's login cookie: on a BeatLeader origin the API answers credentialed CORS requests; the dev proxy
// forwards no cookies (logged out).
export function fetchWithLogin(url, options = {}) {
	return fetch(net(url), {...options, credentials: 'include'});
}

// The logged-in user ({player: {id, role, ...}}), null when logged out or unreachable; one request per page.
let loggedInUser = null;
export function currentUser() {
	if (!loggedInUser) {
		loggedInUser = fetchWithLogin(getApiUrl() + '/user')
			.then(r => (r.ok ? r.json() : null))
			.catch(() => null);
	}
	return loggedInUser;
}

// A byte range [from, to) (no `to`: to the end); anything but 206 fails (no range support: the caller loads it whole).
export async function fetchRange(url, from, to, signal) {
	const response = await fetch(net(url), {headers: {Range: `bytes=${from}-${to ? to - 1 : ''}`}, signal});
	if (response.status != 206) {
		throw new Error(`Range request answered with ${response.status}`);
	}
	return response;
}

export function fetchRangeBytes(url, from, to, signal) {
	const request = fetchRange(url, from, to, signal).then(response => response.arrayBuffer());
	request.catch(() => {});
	return request;
}

// `signal` cancels a body fetched without it (a prefetched response).
export async function readChunks(response, onChunk, signal = null) {
	const reader = response.body.getReader();
	while (true) {
		const {done, value} = await reader.read();
		if (done) return;
		if (signal && signal.aborted) {
			reader.cancel().catch(() => {});
			throw new DOMException('The load was aborted', 'AbortError');
		}
		onChunk(value);
	}
}
