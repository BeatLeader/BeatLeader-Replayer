// Network helpers; on localhost BeatLeader / BeatSaver go through the dev server's proxy (the API sends no CORS headers).

import * as boot from "../boot-pkg.ts";
import { SERVER_PROXY } from "./runtime.ts";

// the dev server proxies every host; a self-hosted server only those that send no CORS headers
const DEV_PROXY = /^(localhost|127\.0\.0\.1|\[::1\])$/.test(location.hostname);
const LOCAL = SERVER_PROXY || DEV_PROXY;
const PROXIED_HOSTS =
  /(^|\.)(beatleader\.(com|xyz|net|pro)|beatsaver\.com|totalbs\.dev)$/;
// CDNs and APIs that answer any origin: fetched straight away they come from the CDN's cache, not through the server
const CORS_HOSTS =
  /^(cdn\.[a-z]+\.beatleader\.(com|xyz|net)|(api\.|cdn\.|r2cdn\.)?beatsaver\.com|ytproxy\.beatleader\.pro)$/;

export function getApiUrl(): string {
  return boot.api_url(location.host);
}

export function replaceCdnUrl(url: string): string {
  return boot.replace_cdn_url(url, location.host);
}

export function normalizeLink(file: string): string {
  return boot.normalize_link(file, getApiUrl());
}

export function dataUrl(name: string): string {
  return DEV_PROXY ? "data/" + name : boot.data_url(name);
}

export function net(url: string): string {
  if (!LOCAL) return url;
  let u: URL;
  try {
    u = new URL(url, location.href);
  } catch {
    return url;
  }
  if (
    u.origin === location.origin ||
    u.protocol !== "https:" ||
    !PROXIED_HOSTS.test(u.hostname) ||
    (!DEV_PROXY && CORS_HOSTS.test(u.hostname))
  )
    return url;
  return `/proxy/${u.hostname}${u.pathname}${u.search}`;
}

// Vivify's bundle repository (Config.BundleRepository): GET <repository><crc> -> {downloadUrl}; it sends no CORS headers.

export async function vivifyMirrorBundle(
  crc: number,
  signal?: AbortSignal,
): Promise<Uint8Array | null> {
  const response = await fetch(boot.vivify_mirror_bundle(crc), { signal });
  return response.ok ? new Uint8Array(await response.arrayBuffer()) : null;
}

// Localhost only (through the dev proxy): a deployed page's request would fail on CORS.
export async function vivifyRepoBundle(
  crc: number,
  signal?: AbortSignal,
): Promise<Uint8Array | null> {
  if (!LOCAL) return null;
  const info: { downloadUrl?: string } | null = await (
    await fetchOk(boot.vivify_repository_info(crc), { signal })
  ).json();
  if (!info || !info.downloadUrl) return null;
  return new Uint8Array(
    await (await fetchOk(info.downloadUrl, { signal })).arrayBuffer(),
  );
}

export async function fetchOk(
  url: string,
  options?: RequestInit,
): Promise<Response> {
  const response = await fetch(net(url), options);
  if (!response.ok) throw new Error(`${response.status} ${url}`);
  return response;
}

// With BeatLeader's login cookie; the dev proxy forwards no cookies (logged out).
export function fetchWithLogin(
  url: string,
  options: RequestInit = {},
): Promise<Response> {
  return fetch(net(url), { ...options, credentials: "include" });
}

export interface LoggedInUser {
  player?: { id: string; role?: string };
}

let loggedInUser: Promise<LoggedInUser | null> | null = null;
export function currentUser(): Promise<LoggedInUser | null> {
  if (!loggedInUser) {
    loggedInUser = fetchWithLogin(getApiUrl() + "/user")
      .then((r) => (r.ok ? r.json() : null))
      .catch(() => null);
  }
  return loggedInUser;
}

// A byte range [from, to); anything but 206 fails (no range support: the caller loads it whole).
export async function fetchRange(
  url: string,
  from: number,
  to?: number | null,
  signal?: AbortSignal,
): Promise<Response> {
  const response = await fetch(net(url), {
    headers: { Range: `bytes=${from}-${to ? to - 1 : ""}` },
    signal,
  });
  if (response.status != 206) {
    throw new Error(`Range request answered with ${response.status}`);
  }
  return response;
}

export function fetchRangeBytes(
  url: string,
  from: number,
  to?: number | null,
  signal?: AbortSignal,
): Promise<ArrayBuffer> {
  const request = fetchRange(url, from, to, signal).then((response) =>
    response.arrayBuffer(),
  );
  request.catch(() => {});
  return request;
}

// `signal` cancels a body fetched without it (a prefetched response).
export async function readChunks(
  response: Response,
  onChunk: (chunk: Uint8Array) => void,
  signal: AbortSignal | null = null,
): Promise<void> {
  const reader = response.body!.getReader();
  while (true) {
    const { done, value } = await reader.read();
    if (done) return;
    if (signal && signal.aborted) {
      reader.cancel().catch(() => {});
      throw new DOMException("The load was aborted", "AbortError");
    }
    onChunk(value);
  }
}
