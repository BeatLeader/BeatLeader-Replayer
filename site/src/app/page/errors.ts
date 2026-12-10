// The page's error box (#error): display 'flex' is the protocol with the head's start guard (app.html).
import {
  mountErrorBox,
  type ErrorContent,
} from "../../islands/page/page-view.svelte.ts";
import { failed_allocation, type Player } from "../pkg/bsr_web.js";
import { bsr, currentTime, page, settings, vivifyOff } from "./state.ts";

const host = document.getElementById("error")!;
let mounted = false;

function show(content: ErrorContent) {
  if (!mounted) {
    mounted = true;
    mountErrorBox(host, page.view);
  }
  page.view.error = content;
  host.style.display = "flex";
}

export function hideError() {
  host.style.display = "none";
}

export function hideStartGuard() {
  if ((window as unknown as { __bsrStartShown?: boolean }).__bsrStartShown)
    hideError();
}

export function fail(message: string) {
  if (crashed()) return;
  show({ kind: "message", text: message });
  bsr.error = message;
}

export function failPreview(message: string, back: () => void) {
  show({ kind: "preview", text: message, back });
}

// An engine panic leaves its message in globalThis.__bsrPanic before the trap reaches the page; the player is unusable after it.
let crashShown = false;
export function crashed(): boolean {
  const panic = (globalThis as { __bsrPanic?: string }).__bsrPanic;
  if (!panic && fault === null) return false;
  if (crashShown) return true;
  crashShown = true;
  bsr.error = panic ? "panic: " + panic : "crash: " + fault;
  crashBox("The player crashed:", panic || fault!);
  return true;
}

// The player's own errors are strings; anything else left a call half done (a trap, or a JS exception thrown through
// the wasm frames) and the player borrowed.
let fault: string | null = null;
function noteFault(error: unknown) {
  if (fault !== null) return;
  const allocation = failed_allocation();
  fault =
    error instanceof WebAssembly.RuntimeError && allocation > 0
      ? "memory allocation of " + allocation + " bytes failed"
      : error instanceof Error
        ? error.name + ": " + error.message
        : String(error);
  console.error("[player] " + fault);
}

function crashBox(heading: string, message: string) {
  try {
    page.song.pause();
  } catch {}
  const reload = (noVivify: boolean) => {
    const url = new URL(location.href);
    if (page.load && page.load.started)
      url.searchParams.set("time", String(Math.round(currentTime() * 1000)));
    if (noVivify) url.searchParams.set("vivify", "0");
    location.replace(url.toString());
  };
  show({
    kind: "crash",
    heading,
    message,
    reload: () => reload(false),
    withoutVivify:
      page.load && page.load.vivifyMap && !vivifyOff
        ? () => reload(true)
        : null,
  });
}

function trapped(error: unknown) {
  if (!(error instanceof WebAssembly.RuntimeError)) return;
  if (!(globalThis as { __bsrPanic?: string }).__bsrPanic) noteFault(error);
  crashed();
}
window.addEventListener("error", (e) => trapped(e.error));
window.addEventListener("unhandledrejection", (e) => trapped(e.reason));

// Safari: wgpu's buffers over a lost device throw inside a call, leaving the player borrowed.
let deviceLost: string | null = null;
export function deviceLostNow(reason: string) {
  if (deviceLost !== null) return;
  deviceLost = reason || "unknown";
  gpuLost = true;
  bsr.error = "device lost: " + deviceLost;
  console.error("[gpu] device lost: " + deviceLost);
  const scaled = (settings.num("pixelRatio") || 1) > 1;
  if (!scaled) {
    crashBox("The graphics device was lost:", deviceLost);
    return;
  }
  try {
    page.song.pause();
  } catch {}
  fail(
    "The graphics device was lost (" +
      deviceLost +
      "). Reloading at resolution scale 1...",
  );
  settings.set("pixelRatio", 1);
  const url = new URL(location.href);
  if (page.load && page.load.started)
    url.searchParams.set("time", String(Math.round(currentTime() * 1000)));
  setTimeout(() => location.replace(url.toString()), 1500);
}

// A panicked call leaves the player borrowed: every later call would throw "recursive use of an object detected".
export function playerDead(): boolean {
  return (
    deviceLost !== null ||
    fault !== null ||
    !!(globalThis as { __bsrPanic?: string }).__bsrPanic
  );
}

export function guardPlayer(player: Player): Player {
  return new Proxy(player, {
    get(target, key) {
      const v = Reflect.get(target, key);
      if (typeof v !== "function") return v;
      return (...args: unknown[]) => {
        if (playerDead()) return undefined;
        try {
          return v.apply(target, args);
        } catch (error) {
          if (typeof error === "string") throw error;
          if (!(globalThis as { __bsrPanic?: string }).__bsrPanic)
            noteFault(error);
          crashed();
          throw error;
        }
      };
    },
  });
}

let gpuLost = false;
export function gpuStatus(halveBudget: () => void) {
  const st = page.player.gpu_status();
  if (!st || gpuLost) return;
  if (st.startsWith("error")) {
    console.warn("[gpu] " + st);
    halveBudget();
    return;
  }
  deviceLostNow(st.slice(6, 200));
}
