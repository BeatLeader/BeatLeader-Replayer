<script lang="ts">
  import type { NotesChoice, PreviewUi } from "./preview.svelte.ts";

  interface Props {
    preview: PreviewUi;
  }

  let { preview }: Props = $props();

  const CHOICES: [NotesChoice, string, string][] = [
    ["cut", "Auto-cut", "Every note cut perfectly on its beat"],
    ["pass", "Pass-through", "The notes fly past untouched, as misses do"],
    [
      "zen",
      "Zen Mode",
      "Hides notes, bombs, chains, arcs, and walls to show only the light show",
    ],
  ];
</script>

<!-- in the Map view tab's Notes row (the settings panel island leaves it to the page) -->
<div
  id="previewNotes"
  class="segmented previewNotes"
  role="group"
  aria-label="Notes"
>
  {#each CHOICES as [choice, label, title] (choice)}<button
      type="button"
      data-notes={choice}
      {title}
      aria-pressed={preview.choice === null
        ? undefined
        : preview.choice === choice}
      onclick={() => preview.setNotes(choice)}
    >
      {label}
    </button>{/each}
</div>
