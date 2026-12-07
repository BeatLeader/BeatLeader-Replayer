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
  <output class="volumeMasterLabel rowValue">30%</output>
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
  <output class="volumeMusicLabel rowValue">100%</output>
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
  <output class="volumeHitsLabel rowValue">50%</output>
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
  <output class="songDelayPercent rowValue">0s</output>
</Row>
