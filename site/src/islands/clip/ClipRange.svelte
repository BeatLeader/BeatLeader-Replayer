<script lang="ts">
  import type { ClipTool } from "./clip.svelte.ts";
  import { clamp, percent } from "./format.ts";

  interface Props {
    clip: ClipTool;
  }

  let { clip }: Props = $props();

  const EDGES = ["from", "until"] as const;
  type Edge = (typeof EDGES)[number];

  let track = $state<HTMLElement>();
  let dragging: Edge | null = null;

  const at = (t: number) => (clip.duration > 0 ? clamp(t / clip.duration) : 0);

  function set(event: PointerEvent) {
    const box = track!.getBoundingClientRect();
    const t = clamp((event.clientX - box.left) / box.width) * clip.duration;
    if (dragging === "from") clip.setFrom(t);
    else clip.setUntil(t);
  }

  // not the timeline's own seek at the pointer
  function down(event: PointerEvent, edge: Edge) {
    if (event.button > 0 || clip.busy) return;
    event.stopPropagation();
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dragging = edge;
    set(event);
  }

  function move(event: PointerEvent) {
    if (dragging) set(event);
  }

  function up() {
    dragging = null;
  }
</script>

<div class="clipRange" bind:this={track}>
  <span
    class="clipSpan"
    style:left={percent(at(clip.from))}
    style:width={percent(at(clip.until) - at(clip.from))}
  ></span>
  {#each EDGES as edge (edge)}
    <button
      type="button"
      class="clipEdge {edge}"
      style:left={percent(at(edge === "from" ? clip.from : clip.until))}
      title={edge === "from" ? "The clip's start" : "The clip's end"}
      aria-label={edge === "from" ? "The clip's start" : "The clip's end"}
      disabled={clip.busy}
      onpointerdown={(event) => down(event, edge)}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
    ></button>
  {/each}
</div>
