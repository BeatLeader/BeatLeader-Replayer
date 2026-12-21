<script lang="ts">
  import type { EditorState } from "../state/state.svelte.ts";
  import {
    songViewToggles as t,
    syncSongView,
    type SongViewPart,
  } from "../sound/songview.svelte.ts";

  let { state: s }: { state: EditorState } = $props();

  syncSongView(() => s);

  const PARTS: [SongViewPart, string, string][] = [
    [
      "grid",
      "Grid",
      "Beat lines at the snap: bars brightest, then beats, then the snap's divisions",
    ],
    [
      "spectrogram",
      "Spectrogram",
      "The spectrogram of the timeline's source (the mix or the chosen stem) left of the lanes",
    ],
    [
      "channels",
      "Sounds",
      "The shown sound channels' hits as lines right of the lanes, one column per channel",
    ],
  ];
</script>

<span class="sep"></span>
{#each PARTS as [part, label, title] (part)}
  {@const isWave = part === "spectrogram" && s.songView === "waveform"}
  <button
    class="settingButton"
    class:on={t[part]}
    onclick={() => t.toggle(part)}
    title={isWave
      ? "The waveform of the timeline's source (the mix or the chosen stem) left of the lanes"
      : title}
  >
    {isWave ? "Waveform" : label}
  </button>
{/each}
<button
  class="settingButton"
  class:on={t.relief}
  disabled={!t.spectrogram || s.songView === "waveform"}
  onclick={() => t.toggle("relief")}
  title="The spectrogram as a 3D landscape, loudness as height (off: a flat 2D image)"
>
  3D
</button>
