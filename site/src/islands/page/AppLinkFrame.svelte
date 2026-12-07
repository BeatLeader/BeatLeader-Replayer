<script lang="ts">
	import type {PageView} from './page-view.svelte.ts';

	let {view}: {view: PageView} = $props();
</script>

<iframe id="appLinkFrame" title="Open in the app" style="display: none" bind:this={view.appFrame}></iframe>
