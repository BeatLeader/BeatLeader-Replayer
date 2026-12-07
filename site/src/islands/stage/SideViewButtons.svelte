<script lang="ts">
  import type { ViewerSettings, ViewName } from "../../app/settings/viewer.ts";

  interface Props {
    viewer: ViewerSettings;
  }

  let { viewer }: Props = $props();

  const views = $derived(viewer.sideViews);

  // in each view's corner
  const PLACES: [ViewName, string][] = [
    ["Back", "right: 0.5%; bottom: 25%"],
    ["Right", "right: 0.5%; top: 25%"],
    ["Top", "left: 0.5%; bottom: 25%"],
    ["Main", "left: 0.5%; top: 25%"],
  ];

  function available(view: ViewName): boolean {
    return view === "Main" ? views.fullscreen !== "Main" : views.enabled[view];
  }
</script>

{#each PLACES as [view, style] (view)}
  <button
    id="orthographic{view}Fullscreen"
    class={[
      "orthoFullscreen",
      available(view) && "available",
      views.fullscreen === view && "inFullscreen",
    ]}
    {style}
    title="Show fullscreen this camera"
    onclick={() => viewer.toggleFullscreen(view)}
  >
    <svg class="enterFullscreen" viewBox="0 0 20 20">
      <path
        d="M7 3H2v5h2V5h3V3zM18 8V3h-5v2h3v3h2zM13 17v-2h3v-3h2v5h-5zM4 12H2v5h5v-2H4v-3z"
      ></path>
    </svg><svg class="exitFullscreen" viewBox="0 0 20 20">
      <path
        d="M8 8V3H6v3H2v2h6zM12 8h6V6h-4V3h-2v5zM12 17v-5h6v2h-4v3h-2zM8 12H2v2h4v3h2v-5z"
      ></path>
    </svg>
  </button>
{/each}
