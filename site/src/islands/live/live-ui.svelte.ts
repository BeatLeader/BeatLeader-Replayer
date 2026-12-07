import type {
  CardView,
  PillView,
  UpNextCardView,
} from "../../app/live/shell/index.ts";

// The live view's pill, channel card and Up next card as src/app/live/live.ts computed them; the menu's page class.
export class LiveUi {
  // null until the first render: the pill says LIVE
  pill = $state.raw<PillView | null>(null);
  card = $state.raw<CardView | null>(null);
  upNext = $state.raw<UpNextCardView | null>(null);
  menu = $state(false);
}
