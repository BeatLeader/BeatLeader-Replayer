<script lang="ts">
  import { on } from "svelte/events";
  import Icon from "#lib/Icon.svelte";
  import type { VolumeKey } from "../../../app/audio/volume.ts";
  import type { ChromeView } from "../view.svelte.ts";

  interface Props {
    ui: ChromeView;
    keys?: boolean;
  }

  let { ui, keys = true }: Props = $props();

  const volume = $derived(ui.volume);
  const keyHint = $derived(keys ? " (↑ / ↓, M mutes)" : "");

  // the wheel moves a popover slider (unless a map's request holds it); on the volume button, the master
  function wheel(key: VolumeKey) {
    return (node: HTMLElement) =>
      on(
        node,
        "wheel",
        (event) => {
          event.preventDefault();
          event.stopPropagation();
          if (!(node as HTMLInputElement).disabled)
            volume.wheel(key, event.deltaY < 0);
        },
        { passive: false },
      );
  }

  function setMixed(on: boolean) {
    volume.setMixed(on);
    ui.emitPanels();
  }
</script>

<!-- a map's settings request holding a level (src/app/settings/map-settings.ts) -->
{#snippet tag(key: VolumeKey)}{#if volume.marks[key]}<span
      class="mapTag"
      title={volume.marks[key].title}
    >
      {volume.marks[key].tag}
    </span>{/if}{/snippet}

<div
  id="volumeControl"
  class="popoverHost"
  class:open={ui.popover === "volumeControl"}
>
  <button
    id="controlsVolume"
    class="barButton"
    title={`Volume${keyHint}`}
    onclick={(event) => {
      event.stopPropagation();
      ui.togglePopover("volumeControl");
    }}
    {@attach wheel("volume")}
  >
    <Icon name={volume.icon} />
  </button>
  <div id="volumeSliderContainer" class="popover" class:mixed={volume.mixed}>
    <div class="popoverTitle">
      Volume <span
        class="segmented volumeMode"
        role="group"
        aria-label="Volume controls"
      >
        <button
          type="button"
          data-mixed="false"
          title="The master volume only"
          class:active={!volume.mixed}
          aria-pressed={!volume.mixed}
          onclick={() => setMixed(false)}
        >
          Simple
        </button><button
          type="button"
          data-mixed="true"
          title="The master, the music's and hit sounds' parts of it and the sound delay"
          class:active={volume.mixed}
          aria-pressed={volume.mixed}
          onclick={() => setMixed(true)}
        >
          Mixer
        </button>
      </span>
    </div>
    <div
      class={["row range", volume.marks.volume?.lock && "mapHeld"]}
      title={`Everything you hear: music and hit sounds${keyHint}`}
    >
      <span class="rowLabel">Master{@render tag("volume")}</span><input
        id="volumeSlider"
        disabled={!!volume.marks.volume?.lock}
        data-key="volume"
        class="settingRange"
        title="Master volume"
        type="range"
        min="0"
        max="1"
        step="0.005"
        value={volume.master}
        oninput={(event) =>
          volume.set("volume", parseFloat(event.currentTarget.value))}
        {@attach wheel("volume")}
      /><output class="volumeMasterLabel rowValue">
        {volume.labels.volume}
      </output>
    </div>
    <div
      class={["row range volMixer", volume.marks.musicMix?.lock && "mapHeld"]}
      title="The music, relative to the master (100%: the master's level)"
    >
      <span class="rowLabel">Music{@render tag("musicMix")}</span><input
        id="musicSlider"
        disabled={!!volume.marks.musicMix?.lock}
        data-key="musicMix"
        class="settingRange"
        title="Music, relative to the master"
        type="range"
        min="0"
        max="1"
        step="0.005"
        value={volume.music}
        oninput={(event) =>
          volume.set("musicMix", parseFloat(event.currentTarget.value))}
        {@attach wheel("musicMix")}
      /><output class="volumeMusicLabel rowValue">
        {volume.labels.musicMix}
      </output>
    </div>
    <div
      class={[
        "row range volMixer",
        volume.marks.hitSoundMix?.lock && "mapHeld",
      ]}
      title="The hit sounds, relative to the master (100%: the master's level)"
    >
      <span class="rowLabel">Hit sounds{@render tag("hitSoundMix")}</span><input
        id="hitSoundSlider"
        disabled={!!volume.marks.hitSoundMix?.lock}
        data-key="hitSoundMix"
        class="settingRange"
        title="Hit sounds, relative to the master"
        type="range"
        min="0"
        max="1"
        step="0.005"
        value={volume.hits}
        oninput={(event) =>
          volume.set("hitSoundMix", parseFloat(event.currentTarget.value))}
        {@attach wheel("hitSoundMix")}
      /><output class="volumeHitsLabel rowValue">
        {volume.labels.hitSoundMix}
      </output>
    </div>
    <div
      class="row range volMixer"
      title="How far the picture runs ahead of the sound (double-click: 0)."
    >
      <span class="rowLabel">Sound delay</span><input
        id="delaySlider"
        data-key="soundDelay"
        class="settingRange"
        title="Sound delay"
        type="range"
        min="-1"
        max="1"
        step="0.01"
        value={volume.delay}
        oninput={(event) => volume.setDelay(event.currentTarget.value)}
        ondblclick={() => volume.setDelay(0)}
      /><output class="songDelayPercent rowValue">{volume.delayLabel}</output>
    </div>
  </div>
</div>
