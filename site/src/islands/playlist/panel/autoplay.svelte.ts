// Autoplay: at a replay's end the next entry after a countdown; a failed load skipped a few times in a row.
import type { PlaylistPanel } from "./playlist-panel.svelte.ts";
import type { PlaylistClient } from "./types.ts";

const COUNTDOWN_SECONDS = 5;
const SKIP_MS = 2000;
const MAX_FAILURES = 3;

export class PlaylistAutoplay {
  counting = $state(false);
  countdownText = $state("");
  readonly #panel: PlaylistPanel;
  readonly #client: () => PlaylistClient;
  #countdown: ReturnType<typeof setInterval> | null = null;
  #skipTimeout: ReturnType<typeof setTimeout> | undefined;
  #failures = 0;
  // the replay playing was opened by autoplay
  #autoplaying = false;

  constructor(panel: PlaylistPanel, client: () => PlaylistClient) {
    this.#panel = panel;
    this.#client = client;
  }

  get #enabled(): boolean {
    return !!this.#client().services.settings.get("playlistAutoplay");
  }

  opened(auto: boolean) {
    this.#autoplaying = auto;
  }

  // another replay is opened
  cancel() {
    this.stopCountdown();
    clearTimeout(this.#skipTimeout);
    this.#autoplaying = false;
  }

  loaded() {
    this.#failures = 0;
  }

  failed() {
    if (this.#autoplaying && this.#enabled && this.#failures < MAX_FAILURES) {
      this.#failures++;
      this.#skipTimeout = setTimeout(
        () => this.#panel.next({ auto: true }),
        SKIP_MS,
      );
    }
  }

  // The replay finished: the next entry in COUNTDOWN_SECONDS unless the replay leaves its end.
  startCountdown() {
    const panel = this.#panel;
    if (
      !panel.active ||
      this.#countdown ||
      !this.#enabled ||
      !panel.hasNeighbor(1)
    )
      return;
    let seconds = COUNTDOWN_SECONDS;
    const countDown = () => {
      if (!this.#client().actions.finished()) {
        this.stopCountdown();
      } else if (seconds === 0) {
        this.stopCountdown();
        panel.next({ auto: true });
      } else {
        this.countdownText = `Next in ${seconds--}s`;
      }
    };
    this.#countdown = setInterval(countDown, 1000);
    this.counting = true;
    countDown();
  }

  stopCountdown() {
    if (this.#countdown) clearInterval(this.#countdown);
    this.#countdown = null;
    this.counting = false;
  }
}
