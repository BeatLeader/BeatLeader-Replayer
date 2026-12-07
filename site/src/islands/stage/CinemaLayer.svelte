<script lang="ts">
  import type { Cinema } from "../../app/cinema/cinema.ts";

  interface Props {
    cinema: Cinema;
  }

  let { cinema }: Props = $props();

  const layer = $derived(cinema.layer);
</script>

<!-- in the page: a detached element stops presenting frames in Chrome -->
<div
  id="cinemaVideo"
  aria-hidden="true"
  style="position: absolute; left: 0; top: 0; width: 1px; height: 1px; overflow: hidden; opacity: 0; pointer-events: none;"
  bind:this={layer.holder}
></div>
{#if layer.notice}
  <div
    class="panelToast shown cinemaNotice"
    role="status"
    style="position: absolute; top: 12px; bottom: auto; z-index: 40;"
  >
    <span>{layer.notice}</span>
    <button
      type="button"
      class="settingButton"
      aria-label="Dismiss"
      onclick={() => (layer.notice = null)}
    >
      ×
    </button>
  </div>
{/if}
