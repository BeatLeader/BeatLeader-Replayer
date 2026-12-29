<script lang="ts">
  import Icon from "#lib/Icon.svelte";

  interface Props {
    src: string;
    video: boolean;
    kind: string;
    class?: string;
  }

  let { src, video, kind, class: extra = "rsCover" }: Props = $props();
  let broken = $state(false);
  const placeholder = $derived(
    kind === "note" ? "note" : kind === "wall" ? "wall" : "saber-presets",
  );
</script>

{#if !src || broken}
  <div class={[extra, "rsNoCover"]}><Icon name={placeholder} /></div>
{:else if video}
  <video
    class={extra}
    {src}
    muted
    autoplay
    loop
    playsinline
    preload="metadata"
    onerror={() => (broken = true)}
  ></video>
{:else}
  <img
    class={extra}
    {src}
    alt=""
    loading="lazy"
    onerror={() => (broken = true)}
  />
{/if}
