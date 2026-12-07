<script lang="ts">
  import { on } from "svelte/events";
  import type { ChromeView } from "../view.svelte.ts";

  interface Props {
    ui: ChromeView;
  }

  let { ui }: Props = $props();

  const speed = $derived(ui.speed);

  function wheel(
    node: HTMLElement,
    step: number,
    stop: boolean,
    from: () => number,
  ) {
    return on(
      node,
      "wheel",
      (event) => {
        event.preventDefault();
        if (stop) event.stopPropagation();
        speed.wheel(from(), event.deltaY < 0, step);
      },
      { passive: false },
    );
  }
</script>

<div
  id="speedControl"
  class="popoverHost"
  class:open={ui.popover === "speedControl"}
>
  <button
    id="speedButton"
    class="barButton pill"
    title={speed.title}
    onclick={(event) => {
      event.stopPropagation();
      ui.togglePopover("speedControl");
    }}
    {@attach (node) => wheel(node, 0.05, false, () => speed.base)}
  >
    <span class="songSpeedPercent">{speed.buttonLabel}</span><span
      class="songEffectiveSpeed"
      class:on={!!speed.effective}
      title="Effective speed around mistakes"
    >
      {speed.effective ? "→ " + speed.effective : ""}
    </span>
  </button>
  <div id="speedPopover" class="popover">
    <div class="popoverTitle">
      Speed <output class="songSpeedPercent">{speed.label}</output>
    </div>
    <input
      id="speedSlider"
      class="settingRange speedSlider"
      title="Replay speed"
      type="range"
      min="0"
      max="2"
      step="0.01"
      value={speed.base}
      oninput={(event) => speed.set(event.currentTarget.value)}
      {@attach (node) =>
        wheel(node, 0.01, true, () =>
          parseFloat((node as HTMLInputElement).value),
        )}
    />
    <div id="speedPresets" class="presetRow">
      {#each speed.presets as preset (preset.label)}<button
          class={preset.modifier ? "modifier" : ""}
          class:active={preset.active}
          data-speed={preset.value}
          title={preset.title}
          onclick={() => speed.set(preset.value)}
        >
          {preset.label}
        </button>{/each}
    </div>
  </div>
</div>
