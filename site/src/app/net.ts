// Network helpers; the hosts' rules are crates/bsr-shell-core's sources through the boot package (./boot-pkg.ts). On a
// localhost page BeatLeader / BeatSaver requests go through the dev server's read-only proxy (/proxy/<host>/<path>): the
// BeatLeader API sends no CORS headers to other origins.

import * as boot from './boot-pkg.ts';
import {SERVER_PROXY} from './runtime.ts';

const LOCAL = SERVER_PROXY || /^(localhost|127\.0\.0\.1|\[::1\])$/.test(location.hostname);
const PROXIED_HOSTS = /(^|\.)(beatleader\.(com|xyz|net|pro)|beatsaver\.com|totalbs\.dev)$/;

// this site's BeatLeader API
export function getApiUrl(): string {
	return boot.api_url(location.host);
}

// a BeatLeader CDN link on this site's domain
export function replaceCdnUrl(url: string): string {
	return boot.replace_cdn_url(url, location.host);
}

// Discord attachments through BeatLeader's mirror, API links to this host's API.
export function normalizeLink(file: string): string {
	return boot.normalize_link(file, getApiUrl());
}

// Game-derived data files by their content-hashed names (data.js): BeatLeader's CDN when deployed, the dev server's
// /data/ route on localhost.
export function dataUrl(name: string): string {
	return LOCAL ? 'data/' + name : boot.data_url(name);
}

export function net(url: string): string {
	if (!LOCAL) return url;
	let u: URL;
	try {
		u = new URL(url, location.href);
	} catch {
		return url;
	}
	if (u.origin === location.origin || u.protocol !== 'https:' || !PROXIED_HOSTS.test(u.hostname)) return url;
	return `/proxy/${u.hostname}${u.pathname}${u.search}`;
}

// Vivify's bundle repository (Vivify Config.BundleRepository): GET <repository><crc> (the Info.dat `_assetBundle` CRC,
// decimal) -> {downloadUrl}. It sends no CORS headers. BeatLeader's map mirror keeps the bundles a mirrored map's zip
// lacks as <crc>.vivify (decimal, unpadded, ACAO *); a miss is a 404.

// null when the mirror has none
export async function vivifyMirrorBundle(crc: number, signal?: AbortSignal): Promise<Uint8Array | null> {
	const r = await fetch(boot.vivify_mirror_bundle(crc), {signal});
	return r.ok ? new Uint8Array(await r.arrayBuffer()) : null;
}

// Localhost only (through the dev proxy): a deployed page's request would fail on CORS. null when it has none.
export async function vivifyRepoBundle(crc: number, signal?: AbortSignal): Promise<Uint8Array | null> {
	if (!LOCAL) return null;
	const info: {downloadUrl?: string} | null = await (await fetchOk(boot.vivify_repository_info(crc), {signal})).json();
	if (!info || !info.downloadUrl) return null;
	return new Uint8Array(await (await fetchOk(info.downloadUrl, {signal})).arrayBuffer());
}

export async function fetchOk(url: string, options?: RequestInit): Promise<Response> {
	const response = await fetch(net(url), options);
	if (!response.ok) throw new Error(`${response.status} ${url}`);
	return response;
}

// With BeatLeader's login cookie: on a BeatLeader origin the API answers credentialed CORS requests; the dev proxy
// forwards no cookies (logged out).
export function fetchWithLogin(url: string, options: RequestInit = {}): Promise<Response> {
	return fetch(net(url), {...options, credentials: 'include'});
}

// BeatLeader's /user answer, as far as the page reads it
export interface LoggedInUser {
	player?: {id: string; role?: string};
}

// The logged-in user, null when logged out or unreachable; one request per page.
let loggedInUser: Promise<LoggedInUser | null> | null = null;
export function currentUser(): Promise<LoggedInUser | null> {
	if (!loggedInUser) {
		loggedInUser = fetchWithLogin(getApiUrl() + '/user')
			.then(r => (r.ok ? r.json() : null))
			.catch(() => null);
	}
	return loggedInUser;
}

// A byte range [from, to) (no `to`: to the end); anything but 206 fails (no range support: the caller loads it whole).
export async function fetchRange(url: string, from: number, to?: number | null, signal?: AbortSignal): Promise<Response> {
	const response = await fetch(net(url), {headers: {Range: `bytes=${from}-${to ? to - 1 : ''}`}, signal});
	if (response.status != 206) {
		throw new Error(`Range request answered with ${response.status}`);
	}
	return response;
}

export function fetchRangeBytes(url: string, from: number, to?: number | null, signal?: AbortSignal): Promise<ArrayBuffer> {
	const request = fetchRange(url, from, to, signal).then(response => response.arrayBuffer());
	request.catch(() => {});
	return request;
}

// `signal` cancels a body fetched without it (a prefetched response).
export async function readChunks(response: Response, onChunk: (chunk: Uint8Array) => void, signal: AbortSignal | null = null): Promise<void> {
	const reader = response.body!.getReader();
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
