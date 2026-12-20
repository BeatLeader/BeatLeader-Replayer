<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { usePanel } from "../context.ts";
  import { SOUND_COLORS, SOUND_ICONS } from "../../../editor/sound/sounds.ts";
  import type { TrackId } from "../../../app/settings/song-view.ts";

  const TRACK_LABELS: Record<TrackId, string> = {
    mix: "Song (mix)",
    drums: "Drums",
    bass: "Bass",
    vocals: "Vocals",
    other: "Other",
  };

  const TRACK_ICONS: Record<TrackId, string> = {
    mix: "music",
    drums: SOUND_ICONS.drums,
    bass: SOUND_ICONS.bass,
    vocals: SOUND_ICONS.vocals,
    other: SOUND_ICONS.other,
  };

  const panel = usePanel();
  const songView = $derived(
    panel.mounted ? (panel.views.songView ?? null) : null,
  );
  const view = $derived(songView?.view);
</script>

<div
  class="row"
  title="Separates the song and finds its drum hits and onsets, as the map editor does, for Sound channels and the tracks below. It runs in this browser; the models (about 200 MB) download once, and the result is kept."
>
  <span class="rowLabel">Sound analysis</span>
  <span class="rowControls">
    {#if view?.busy}
      <button
        type="button"
        class="settingButton"
        onclick={() => songView?.cancel()}
      >
        Cancel
      </button>
    {:else}
      <button
        type="button"
        class="settingButton"
        id="analyzeSongButton"
        disabled={!view?.ready || view.analyzed}
        onclick={() => songView?.analyze()}
      >
        Analyze the song
      </button>
    {/if}
  </span>
</div>
{#if view?.status}
  <p class="hint" id="analyzeSongStatus">
    {view.status}{view.busy ? "…" : ""}
    {#if view.progress !== null}
      {Math.round(view.progress * 100)}%
    {/if}
  </p>
{/if}
{#if view?.analyzed}
  <div
    class="row"
    title="Which separated track the spectrogram shows: the whole song or one of its parts."
  >
    <span class="rowLabel" id="songViewTrackLabel">Track</span>
    <span class="trackIcon"><Icon name={TRACK_ICONS[view.track]} /></span>
    <select
      id="songViewTrack"
      class="settingSelect"
      aria-labelledby="songViewTrackLabel"
      value={view.track}
      onchange={(event) =>
        songView?.setTrack(event.currentTarget.value as TrackId)}
    >
      {#each view.tracks as track (track)}
        <option value={track}>
          {TRACK_LABELS[track]}
        </option>
      {/each}
    </select>
  </div>
  <div
    class="row"
    title="Play the chosen track in place of the song, in step with it."
  >
    <span class="rowLabel" id="songViewHearTrackLabel">
      Hear this track only
    </span>
    <label class="switch">
      <input
        type="checkbox"
        id="songViewHearTrack"
        aria-labelledby="songViewHearTrackLabel"
        disabled={view.track === "mix"}
        checked={view.hear}
        onchange={(event) => songView?.setHear(event.currentTarget.checked)}
      /><span class="slider"></span>
    </label>
  </div>
  <div
    class="soundChips"
    id="songViewSounds"
    role="group"
    aria-label="Sound channels shown"
  >
    {#each view.channels as channel (channel.id)}
      <button
        type="button"
        class="soundChip"
        class:on={view.sounds.includes(channel.id)}
        style:--sound={SOUND_COLORS[channel.id]}
        aria-pressed={view.sounds.includes(channel.id)}
        title={`${channel.label}: its hits as a column right of the lanes`}
        onclick={() => songView?.toggleSound(channel.id)}
      >
        <Icon name={SOUND_ICONS[channel.id]} />
        {channel.label}
      </button>
    {/each}
  </div>
{/if}

<style>
  .trackIcon {
    display: inline-flex;
    color: var(--dim);
  }
  .soundChips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 4px 10px 8px;
  }
  .soundChip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border: 1px solid transparent;
    border-radius: 999px;
    padding: 4px 10px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--dim);
    font-size: 12px;
    cursor: pointer;
  }
  .soundChip :global(.icon) {
    color: var(--sound);
    opacity: 0.5;
  }
  .soundChip.on {
    border-color: var(--sound);
    background: color-mix(in srgb, var(--sound) 16%, transparent);
    color: var(--text);
  }
  .soundChip.on :global(.icon) {
    opacity: 1;
  }
  .soundChip:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
</style>
