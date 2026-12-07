<script lang="ts">
  interface Props {
    url: string | null | undefined;
  }

  let { url }: Props = $props();
</script>

{#if url}
  <img
    class="startCover"
    src={url}
    alt=""
    loading="lazy"
    decoding="async"
    referrerpolicy="no-referrer"
  />
{:else}
  <span class="startCover"></span>
{/if}
