<script lang="ts">
  import ModeIcon from "./ModeIcon.svelte";
  import type { PreviewUi } from "./preview.svelte.ts";

  interface Props {
    preview: PreviewUi;
  }

  let { preview }: Props = $props();
</script>

<!-- the whole chip opens the picker: on a phone only its badge shows -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  id="previewChip"
  class="chip previewChip"
  hidden={!preview.active}
  style="cursor: pointer"
  bind:this={preview.chip}
  onclick={(event) => {
    event.stopPropagation();
    preview.toggle();
  }}
>
  <span class="previewBadge" title={preview.badge || ""}>
    <ModeIcon file={preview.icon(preview.badge)} />
  </span><span class="chipText">
    <span class="chipTitle">Difficulty</span><span class="chipSub">
      <button
        type="button"
        id="previewDifficulty"
        class="previewDifficulty"
        aria-haspopup="dialog"
        aria-expanded={preview.pickerOpen}
        title="Difficulty and characteristic"
        bind:this={preview.button}
      >
        {preview.text}
      </button>
    </span>
  </span>
</div>
