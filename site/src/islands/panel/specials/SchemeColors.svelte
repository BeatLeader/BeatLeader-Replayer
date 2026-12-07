<script lang="ts">
	import type {Special} from '../panel.ts';
	import {usePanel} from '../settings-panel.svelte.ts';

	let {item}: {item: Extract<Special, {special: 'schemeColors'}>} = $props();

	const panel = usePanel();
	// src/app/colors.ts's, once the island is in
	const colors = $derived(panel.mounted ? (panel.views.colors ?? null) : null);
</script>

<div class="schemeGrid">
	{#each item.cells as cell}
		<label class={['schemeColor', cell.lights && 'lightsColor']} title={cell.title}>
			<input type="color" id={cell.key} value={colors ? panel.text(cell.key) : undefined} oninput={event => colors?.input(cell.key, event.currentTarget.value)} />
			<span>{cell.label}</span>
		</label>
	{/each}
</div>
