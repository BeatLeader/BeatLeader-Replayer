// Gzip downloads inflated in pack-worker.ts; environment packs can start before the player exists.

import { dataUrl } from "../net/net.ts";
import { loadsAstcBuilds, packFile, type PackFiles } from "./pack-build.ts";
import type { PackRequest, PackMessage } from "./pack-worker.ts";
import DATA from "../../../../shared/data.json" with { type: "json" };

let worker: Worker | null = null;
let nextId = 1;
const streams = new Map<number, InflateStream>();

function ensureWorker(): Worker {
  if (worker) return worker;
  worker = new Worker(new URL("./pack-worker.ts", import.meta.url), {
    type: "module",
  });
  worker.onmessage = (e: MessageEvent<PackMessage>) => {
    const d = e.data;
    const s = streams.get(d.id);
    if (!s) return;
    if ("chunk" in d) {
      s.push(new Uint8Array(d.chunk));
    } else if ("received" in d) {
      s.received = d.received;
      s.total = d.total;
    } else {
      streams.delete(d.id);
      if ("done" in d) s.end();
      else s.fail(new Error(d.error));
    }
  };
  return worker;
}

export class InflateStream {
  url = "";
  queue: Uint8Array[] = [];
  waiting: {
    resolve: (chunk: Uint8Array | null) => void;
    reject: (error: Error) => void;
  } | null = null;
  done = false;
  error: Error | null = null;
  bytes = 0;
  // compressed bytes downloaded, against the pack's length (0: unknown)
  received = 0;
  total = 0;
  startedAt = performance.now();
  endedAt: number | null = null;

  push(chunk: Uint8Array) {
    this.bytes += chunk.length;
    if (this.waiting) {
      const w = this.waiting;
      this.waiting = null;
      w.resolve(chunk);
    } else {
      this.queue.push(chunk);
    }
  }

  end() {
    this.done = true;
    this.endedAt = performance.now();
    if (this.waiting) this.waiting.resolve(null);
    this.waiting = null;
  }

  fail(error: Error) {
    this.error = error;
    if (this.waiting) this.waiting.reject(error);
    this.waiting = null;
  }

  next(): Promise<Uint8Array | null> {
    if (this.queue.length) return Promise.resolve(this.queue.shift()!);
    if (this.error) return Promise.reject(this.error);
    if (this.done) return Promise.resolve(null);
    return new Promise(
      (resolve, reject) => (this.waiting = { resolve, reject }),
    );
  }
}

export function inflate(url: string | Promise<string>): InflateStream {
  const id = nextId++;
  const stream = new InflateStream();
  streams.set(id, stream);
  const request = (url: string) => {
    stream.url = new URL(url, location.href).href;
    stream.startedAt = performance.now();
    ensureWorker().postMessage({ id, url: stream.url } satisfies PackRequest);
  };
  if (typeof url === "string") request(url);
  else
    url.then(request, (error: Error) => {
      streams.delete(id);
      stream.fail(error);
    });
  return stream;
}

export async function inflateAll(
  url: string | Promise<string>,
): Promise<Uint8Array> {
  const stream = inflate(url);
  const parts: Uint8Array[] = [];
  for (let c: Uint8Array | null; (c = await stream.next());) parts.push(c);
  if (parts.length === 1) return parts[0];
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

const packs = new Map<string, InflateStream>();

let astcSupported: Promise<boolean> | null = null;

function loadsAstc(): Promise<boolean> {
  astcSupported ??= (async () => {
    const adapter = await navigator.gpu
      ?.requestAdapter({ powerPreference: "high-performance" })
      .catch(() => null);
    return !!adapter && loadsAstcBuilds(adapter.features);
  })();
  return astcSupported;
}

// the classic stage is not game-derived: it ships with the page
export async function packUrl(env: string): Promise<string> {
  if (env === "classic") return "assets/classic.bsenv.gz";
  const astcPacks = DATA.astcPacks as PackFiles;
  const astc = !!astcPacks[env] && (await loadsAstc());
  const name = packFile(env, DATA.packs as PackFiles, astcPacks, astc);
  if (!name) throw new Error(`no environment pack "${env}"`);
  return dataUrl(name);
}

export function startPack(env: string): InflateStream {
  let stream = packs.get(env);
  if (!stream) packs.set(env, (stream = inflate(packUrl(env))));
  return stream;
}

export function dropPack(env: string) {
  packs.delete(env);
}

export function takePack(env: string): InflateStream {
  const stream = packs.get(env) || inflate(packUrl(env));
  packs.delete(env);
  return stream;
}
