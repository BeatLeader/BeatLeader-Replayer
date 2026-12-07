<svelte:options runes={true} />

<div class="row range phoneOnly" title="Replay speed">
  <span class="rowLabel">Speed</span>
  <input
    class="settingRange speedSlider"
    title="Replay speed"
    type="range"
    min="0"
    max="2"
    step="0.01"
  />
  <output class="songSpeedPercent rowValue">1x</output>
</div>
