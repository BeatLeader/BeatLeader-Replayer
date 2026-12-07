// The views' tiles, the players' render quality and the tiles' labels.
import type { TileLabel } from "../../islands/compositor/compositor-view.svelte.ts";
import { placements, type Placed, type ViewSpec } from "./protocol.ts";
import type { Values } from "../settings/settings.ts";
import type { EntryLive } from "./entry.ts";
import { compositor } from "./state.ts";
import { ended } from "./status.ts";

function viewList(): ViewSpec[] {
  return (
    compositor.config.views ||
    compositor.config.players.map((p) => ({ id: p.id, player: p.id }))
  );
}
export function visibleViews(): Placed[] {
  return placements(
    viewList(),
    compositor.config.layout,
    compositor.config.focus,
    compositor.config.players,
    compositor.cssWidth / compositor.cssHeight,
  );
}
export function quality(): Values {
  const count = visibleViews().length;
  return {
    showHud: false,
    hitScores: false,
    antiAliasing: "0",
    mirrorQuality: "off",
    screenDisplacementEffects: false,
    reducedDebris: true,
    // the single viewer's side view from behind is a page control, not part of a POV
    orthographicBackEnabled: false,
    gameTrailLength: count > 4 ? 8 : count > 2 ? 10 : 12,
    pixelRatio: count > 4 ? 0.65 : count > 2 ? 0.75 : 0.85,
  };
}

export function updateLabels() {
  compositor.page.labels = visibleViews().map((view): TileLabel => ({
    view: view.id,
    rect: view.rect,
    name: compositor.players.get(view.player)?.spec.name || view.player,
    nameShown: compositor.config.showNames,
    color: view.textColor || undefined,
    status: "",
    waiting: false,
    background: undefined,
  }));
}

export function updateLabelStates(views: Placed[]) {
  for (const label of compositor.page.labels) {
    const view = views.find((v) => v.id === label.view);
    const entry = view && compositor.players.get(view.player);
    const waiting =
      !!view?.waitingText && !entry?.error && (!entry?.drawn || ended(entry));
    label.waiting = waiting;
    label.background =
      (waiting || !entry?.drawn) && view?.background
        ? view.background
        : undefined;
    label.status =
      entry?.error ||
      (waiting
        ? view!.waitingText!
        : entry?.ready
          ? ""
          : entry?.status ||
            (entry?.live as EntryLive | undefined)?.status ||
            "Waiting for replay");
  }
}
