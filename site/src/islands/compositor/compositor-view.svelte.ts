// The compositor page's own elements (src/app/compositor.ts draws the players): the views' labels, audio button, error line.
import { flushSync, mount } from "svelte";
import CompositorPage from "./CompositorPage.svelte";

// [x, y, width, height] in normalized canvas coordinates
type Rect = [number, number, number, number];

export interface TileLabel {
  view: string;
  rect: Rect;
  name: string;
  nameShown: boolean;
  // the view's own text colour
  color: string | undefined;
  // the player's error or status, or the view's waiting text
  status: string;
  // the view's waiting text and background stand in while its player has nothing on screen
  waiting: boolean;
  background: string | undefined;
}

export class CompositorView {
  labels = $state<TileLabel[]>([]);
  // shown while the browser holds the audio until a click
  audioBlocked = $state(false);
  error = $state<string | null>(null);
  canvas!: HTMLCanvasElement;
  onAudioClick = () => {};
}

// The elements in `target`, the canvas in place at once.
export function mountCompositor(target: HTMLElement): CompositorView {
  const view = new CompositorView();
  mount(CompositorPage, { target, props: { view } });
  flushSync();
  return view;
}
