<svelte:options runes={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
</script>

<div class="buttonColumn">
  <button
    id="openInAppButton"
    class="settingButton"
    title="Open this replay in the app, at this time and camera."
  >
    <Icon name="up-right" /> Watch in the Beat Saber Replayer app
  </button>
  <p class="hint">
    Don't have the app? <a
      class="inlineLink"
      href="https://beatleader.com/app"
      target="_blank"
      rel="noopener"
    >
      Get it here
    </a>
  </p>
</div>
