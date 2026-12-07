// crates/bsr-shell-live as the lazy wasm package ./pkg-live: values cross as JSON, bytes as Uint8Array.
import init, * as wasm from "../../pkg-live/bsr_live_web.js";
import type { Json } from "./types.ts";

await init();

export { wasm };

export const json = (value: unknown): string => JSON.stringify(value) ?? "null";
export const parse = (text: string): Json => JSON.parse(text);
export const optional = (value: unknown): string | undefined =>
  value === null || value === undefined ? undefined : String(value);
