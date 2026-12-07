<script lang="ts">
	let {url}: {url: string | null | undefined} = $props();
</script>

{#if url}
	<img class="startCover" src={url} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" />
{:else}
	<span class="startCover"></span>
{/if}
