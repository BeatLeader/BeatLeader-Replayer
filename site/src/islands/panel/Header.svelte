<script lang="ts">
	import type {Header} from './panel.ts';
	import {usePanel} from './settings-panel.svelte.ts';

	let {item}: {item: Header} = $props();

	const panel = usePanel();
	const resettable = $derived(panel.sectionControls(item).length > 0);
</script>

<h3 id={item.id} data-camera={item.camera} class={resettable && panel.sectionChanged(item) ? 'changed' : undefined}>
	{item.header}{#if resettable}<button
			type="button"
			class="sectionReset"
			title={`Reset "${item.header}" to its defaults`}
			onclick={() => panel.resetSection(item)}>Reset</button
		>{/if}
</h3>
