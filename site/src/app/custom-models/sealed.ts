import type { Kind } from "../../islands/panel/custom-model-views.svelte.ts";
import {
  CustomModelError,
  custom_model_pack_version,
  custom_url_name,
} from "../pkg/bsr_web.js";
import { failure } from "./packs.ts";
import type { SealedAnswer, SealedRequest } from "./sealed-worker.ts";
import type { Progress } from "./sources.ts";
import { wasmTables } from "./tables.ts";

export const SEALED_VERSION = 1;

const OPEN_MS = 90000;

export interface SealedModel extends SealedRequest {
  name: string;
  author: string;
}

const text = (value: unknown) => (typeof value === "string" ? value : "");

const fetchable = ({ protocol }: URL) =>
  protocol === "https:" || protocol === "http:";

/** What a sealed model's URL answered, its own URLs resolved against where it came from; null when it isn't one. */
export function sealedModel(value: unknown, from: string): SealedModel | null {
  const answer = (value ?? {}) as Record<string, unknown>;
  if (answer.sealed !== SEALED_VERSION) return null;

  const resolved = (field: string): string | null => {
    const url = text(answer[field]);
    if (!url || !URL.canParse(url, from)) return null;
    const parsed = new URL(url, from);
    return fetchable(parsed) ? parsed.href : null;
  };
  const opener = resolved("opener");
  const data = resolved("data");
  const key = resolved("key");
  if (!opener || !data || !key) return null;
  return {
    opener,
    data,
    key,
    ticket: text(answer.ticket),
    name: text(answer.name),
    author: text(answer.author),
  };
}

export async function sealedPack(
  kind: Kind,
  source: string,
  progress: Progress,
): Promise<ArrayBuffer> {
  const url = URL.canParse(source, location.href)
    ? new URL(source, location.href)
    : null;
  if (!url || !fetchable(url)) throw failure(kind, CustomModelError.Scheme);
  url.searchParams.set("pack", String(custom_model_pack_version()));

  const unnamed = wasmTables().info[kind].unnamed;
  progress("downloading", unnamed);
  const response = await fetch(url, { signal: AbortSignal.timeout(60000) });
  if (!response.ok)
    throw failure(kind, CustomModelError.Download, response.status);
  const model = sealedModel(
    await response.json().catch(() => null),
    response.url,
  );
  if (!model) throw failure(kind, CustomModelError.Sealed);

  const name = model.name || custom_url_name(source) || unnamed;
  progress("downloading", name, model.author);
  return open(kind, model, () => progress("converting", name, model.author));
}

function open(
  kind: Kind,
  { opener, data, key, ticket }: SealedModel,
  downloaded: () => void,
): Promise<ArrayBuffer> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./sealed-worker.ts", import.meta.url), {
      type: "module",
    });
    const finish = (settle: () => void) => {
      clearTimeout(timer);
      worker.terminate();
      settle();
    };
    const fail = (error: Error) => finish(() => reject(error));
    const timer = setTimeout(
      () => fail(failure(kind, CustomModelError.ConversionTimeout)),
      OPEN_MS,
    );

    worker.onerror = () => fail(failure(kind, CustomModelError.Sealed));
    worker.onmessage = ({ data: answer }: MessageEvent<SealedAnswer>) => {
      if ("stage" in answer) downloaded();
      else if ("pack" in answer) finish(() => resolve(answer.pack));
      else if ("status" in answer)
        fail(failure(kind, CustomModelError.Download, answer.status));
      else {
        console.warn("sealed model:", answer.error);
        fail(failure(kind, CustomModelError.Sealed));
      }
    };
    worker.postMessage({ opener, data, key, ticket } satisfies SealedRequest);
  });
}
