<script lang="ts">
  import Icon from "#lib/Icon.svelte";

  interface Props {
    url: string | null | undefined;
    icon: string;
  }

  // `icon`: the placeholder's, also for a picture that does not load
  let { url, icon }: Props = $props();

  let broken = $state<string | null>(null);
</script>

{#if url && broken !== url}<img
    class="playlistItemCover"
    src={url}
    alt=""
    draggable="false"
    onerror={() => (broken = url)}
  />{:else}<span class="playlistItemCover"><Icon name={icon} /></span>{/if}
