<script lang="ts">
  import type { HudCanvas } from "./hud-layer.svelte.ts";

  interface Props {
    button: HudCanvas;
    loading: HudCanvas;
    gesture: HudCanvas;
    onRestart: () => void;
    onHover: (on: boolean) => void;
  }

  let { button, loading, gesture, onRestart, onHover }: Props = $props();
</script>

<!-- the RESTART SONG panel's click target: transparent, the engine draws the panel -->
<canvas
  id="restartButton"
  class:hidden={!button.visible}
  style="opacity: 0"
  bind:this={button.canvas}
  onclick={(e) => {
    e.stopPropagation();
    onRestart();
  }}
  onmouseenter={() => onHover(true)}
  onmouseleave={() => onHover(false)}
></canvas>
<canvas class:hidden={!loading.visible} bind:this={loading.canvas}></canvas>
<canvas class:hidden={!gesture.visible} bind:this={gesture.canvas}></canvas>
