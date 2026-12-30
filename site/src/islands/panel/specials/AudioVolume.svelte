<svelte:options runes={true} />

<script lang="ts">
  import { AUDIO_ROWS } from "../model.ts";
  import Row from "../items/Row.svelte";
</script>

<!-- the page binds these controls by data-key, as the bar's volume popover's -->
<Row item={AUDIO_ROWS.mode}>
  <span class="segmented volumeMode" role="group" aria-label="Volume popover">
    <button type="button" data-mixed="false">Simple</button>
    <button type="button" data-mixed="true">Mixer</button>
  </span>
</Row>
<Row item={AUDIO_ROWS.master} kind="range">
  <input
    id="masterSettingsSlider"
    data-key="volume"
    class="settingRange"
    type="range"
    min="0"
    max="1"
    step="0.005"
    value="0.3"
  />
  <span class="rowValue typedValue">
    <input
      data-typed="volume"
      type="number"
      aria-label="Master"
      value="30"
      step="1"
    />%
  </span>
</Row>
<Row item={AUDIO_ROWS.music} kind="range">
  <input
    id="musicSettingsSlider"
    data-key="musicMix"
    class="settingRange"
    type="range"
    min="0"
    max="1"
    step="0.005"
    value="1"
  />
  <span class="rowValue typedValue">
    <input
      data-typed="musicMix"
      type="number"
      aria-label="Music"
      value="100"
      step="1"
    />%
  </span>
</Row>
<Row item={AUDIO_ROWS.hits} kind="range">
  <input
    id="hitSoundSettingsSlider"
    data-key="hitSoundMix"
    class="settingRange"
    type="range"
    min="0"
    max="1"
    step="0.005"
    value="0.5"
  />
  <span class="rowValue typedValue">
    <input
      data-typed="hitSoundMix"
      type="number"
      aria-label="Hit sounds"
      value="50"
      step="1"
    />%
  </span>
</Row>
<Row item={AUDIO_ROWS.delay} kind="range">
  <input
    id="delaySettingsSlider"
    data-key="soundDelay"
    class="settingRange"
    type="range"
    min="-1"
    max="1"
    step="0.01"
    value="0"
  />
  <span class="rowValue typedValue">
    <input
      data-typed="soundDelay"
      type="number"
      aria-label="Sound delay"
      value="0"
      step="0.01"
    />s
  </span>
</Row>
