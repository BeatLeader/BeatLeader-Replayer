<script lang="ts">
  import type { InspectTool } from "./inspect.svelte.ts";

  interface Props {
    tool: InspectTool;
  }

  let { tool }: Props = $props();

  const WIDTH = 10000;

  const path = $derived(
    tool.duration > 0
      ? tool.marks
          .map((time) => `M${Math.round((time / tool.duration) * WIDTH)} 0V10`)
          .join("")
      : "",
  );
</script>

<svg
  class="inspectTimeline"
  viewBox="0 0 {WIDTH} 10"
  preserveAspectRatio="none"
  aria-hidden="true"
>
  <path d={path} />
</svg>
