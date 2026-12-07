<script lang="ts">
  import type { CompositorView } from "./compositor-view.svelte.ts";

  interface Props {
    view: CompositorView;
  }

  let { view }: Props = $props();

  const percent = (n: number) => `${n * 100}%`;
</script>

<canvas id="view" aria-label="Replay compositor" bind:this={view.canvas}
></canvas>
<div id="labels">
  {#each view.labels as label (label.view)}
    <div
      class={["tile-label", label.waiting && "waiting"]}
      data-view={label.view}
      style:left={percent(label.rect[0])}
      style:top={percent(label.rect[1])}
      style:width={percent(label.rect[2])}
      style:height={percent(label.rect[3])}
      style:color={label.color}
      style:background={label.background}
    >
      <strong hidden={!label.nameShown}>{label.name}</strong><span>
        {label.status}
      </span>
    </div>
  {/each}
</div>
<button
  id="play"
  type="button"
  hidden={!view.audioBlocked}
  onclick={() => view.onAudioClick()}
>
  Click to enable audio
</button>
<div id="error" role="alert" hidden={view.error === null}>{view.error}</div>
