// The map view's parts of the chrome, registered on it (ChromeView.mapTools) by src/app/page/setup.ts.
import type { Bookmarks } from "./bookmarks.svelte.ts";
import type { EffectsToggle } from "./effects-toggle.svelte.ts";
import type { SeekSteps } from "./seek-steps.svelte.ts";

export class MapTools {
  readonly seekSteps: SeekSteps;
  readonly bookmarks: Bookmarks;
  readonly effects: EffectsToggle;

  constructor(
    seekSteps: SeekSteps,
    bookmarks: Bookmarks,
    effects: EffectsToggle,
  ) {
    this.seekSteps = seekSteps;
    this.bookmarks = bookmarks;
    this.effects = effects;
  }
}
