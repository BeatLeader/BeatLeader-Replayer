<svelte:options runes={true} />

<div
  class="row"
  id="customHitSoundRow"
  title="A sound file (.mp3, .wav, .ogg) with its hit at 0.185 s."
>
  <span class="rowLabel">Custom sound</span>
  <span class="rowControls">
    <button id="hitsoundsButton" class="settingButton">Choose file</button>
  </span>
  <input
    id="hitSoundPicker"
    style="display: none"
    type="file"
    accept=".mp3, .wav, .ogg"
  />
</div>
