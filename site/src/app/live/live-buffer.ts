// How far behind a live stream's newest frame to play: just far enough that the next chunk arrives before the
// playhead needs it. Learned from when chunks arrive, how far each moves the edge and how late cuts come in.

// The longest wait for a chunk within this many seconds sets the delay
const WINDOW = 20;
// A longer silence is a pause or an outage: measuring starts again after it
const STALL = 3;
// Stay this far behind the newest frame or cut even when chunks arrive on time: the players hold within 0.1–0.25 s
const HEADROOM = 0.3;
const MIN_DELAY = 0.35;
const MAX_DELAY = 4;
// Until this many chunks have arrived the measurement is a guess, and the start delay is used
const WARMUP = 6;
const START_DELAY = 0.8;

// A hitch of the page (a long task, a slow frame) holds every socket message back although the stream was on time.
// Arrivals during or just after one are not measured.
const HITCH = 0.15;
const BEAT_MS = 50;

let lastBeat = -Infinity;
let hitchEnd = -Infinity;
let beating = false;

function listen() {
  if (beating) return;
  beating = true;
  lastBeat = performance.now() / 1000;

  const beat = setInterval(() => {
    const now = performance.now() / 1000;
    if (now - lastBeat > HITCH) hitchEnd = now;
    lastBeat = now;
  }, BEAT_MS) as unknown as { unref?(): void };

  // In Node (the tests) the beat must not keep the process alive
  beat.unref?.();
}

function pageHitched(at: number): boolean {
  return at - lastBeat > HITCH || at - hitchEnd < HITCH;
}

interface Arrival {
  at: number;
  edge: number;
  hitched: boolean;
}

export class LiveBuffer {
  #arrivals: Arrival[] = [];
  #lateEvents: { at: number; late: number }[] = [];

  constructor() {
    listen();
  }

  reset() {
    this.#arrivals = [];
    this.#lateEvents = [];
  }

  // A chunk moved the newest frame to `edge`; `earliestEvent` is the song time of its first cut, if it has one.
  // `at` is when it arrived, now by default; a chunk that arrived during a hitch of the page is not measured.
  arrive(
    edge: number | null,
    earliestEvent: number | null = null,
    at = performance.now() / 1000,
    hitched = pageHitched(at),
  ) {
    const last = this.#arrivals.at(-1);
    if (last && at - last.at > STALL) this.reset();

    if (edge !== null && (!last || edge > last.edge || at - last.at > STALL))
      this.#arrivals.push({ at, edge, hitched });
    if (edge !== null && earliestEvent !== null)
      this.#lateEvents.push({ at, late: Math.max(0, edge - earliestEvent) });

    const since = at - WINDOW;
    while (this.#arrivals.length > 2 && this.#arrivals[0].at < since)
      this.#arrivals.shift();
    while (this.#lateEvents.length && this.#lateEvents[0].at < since)
      this.#lateEvents.shift();
  }

  get measured(): boolean {
    return this.#arrivals.length >= WARMUP;
  }

  // Song seconds behind the newest frame. `rate` is song seconds per real second.
  delay(rate = 1): number {
    if (!this.measured) return START_DELAY;

    const arrivals = this.#arrivals;
    let lag = Infinity;
    for (const { at, edge } of arrivals) lag = Math.min(lag, at * rate - edge);

    // How stale the edge got before each next chunk, beyond the stream's best latency
    let wait = 0;
    for (let i = 1; i < arrivals.length; i++) {
      if (arrivals[i].hitched) continue;
      wait = Math.max(wait, arrivals[i].at * rate - arrivals[i - 1].edge - lag);
    }

    const late = Math.max(0, ...this.#lateEvents.map((e) => e.late));
    const delay = Math.max(wait, late) + HEADROOM;
    return Math.min(MAX_DELAY, Math.max(MIN_DELAY, delay));
  }

  // The song time to play now: where the edge would be with the stream's best latency, less the delay.
  target(rate = 1, now = performance.now() / 1000): number | null {
    if (!this.measured) return null;

    let lag = Infinity;
    for (const { at, edge } of this.#arrivals)
      lag = Math.min(lag, at * rate - edge);
    return now * rate - lag - this.delay(rate);
  }
}
