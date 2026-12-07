// A DOM item of the in-world HUD (src/app/hud/hud.ts places and paints it): shown or not, and its canvas once mounted.
export class HudCanvas {
  visible = $state(false);
  canvas = $state.raw<HTMLCanvasElement | null>(null);
}
