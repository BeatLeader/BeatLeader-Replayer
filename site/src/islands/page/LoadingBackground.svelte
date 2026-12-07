<script lang="ts">
	import type {LoadingBackground} from './loading-background.svelte.ts';

	let {background}: {background: LoadingBackground} = $props();
</script>

<div id="loadBg" class={{on: background.on}} aria-hidden="true">
	{#each background.layers as layer}
		<img alt="" src={layer.src} data-env={layer.env} class={{shown: layer.shown}} />
	{/each}
</div>
