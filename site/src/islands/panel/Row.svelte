<script lang="ts">
	import type {Snippet} from 'svelte';
	import type {RowBase} from './panel.ts';
	import {usePanel} from './settings-panel.svelte.ts';

	let {item, kind, cat, children}: {item: RowBase; kind?: string; cat?: string; children: Snippet} = $props();

	const panel = usePanel();
	const row = $derived(panel.row(item));
	const marks = $derived(panel.rowMarks(row));
	const resettable = $derived(panel.rowControls(row).length > 0);
</script>

<div
	id={item.id}
	class={['row', kind, item.class, panel.rowClasses(row)]}
	data-jump={item.jump}
	data-cat={cat}
	data-mode={cat ? panel.paintMode(row) : undefined}
	style={panel.rowStyle(row)}
	hidden={panel.hidden(item, row.condition)}
	title={panel.rowTitle(row)}
	{@attach panel.attachRow(row)}
	{@attach panel.lockRow(row)}
>
	<span class="rowLabel" id={panel.mounted && row.labelId ? row.labelId : undefined}
		>{#if item.marker}<img class="markerIcon" src={item.marker} alt="" />{/if}{item.label}{#each marks as mark}<span
				class={['mapTag', mark.tag === 'Vivify' && 'vivify']}
				title={mark.title}>{mark.tag}</span
			>{/each}{#if resettable}<button
				type="button"
				class="rowReset"
				aria-label="Reset to default"
				title={panel.resetTitle(row)}
				onclick={event => panel.resetRow(event, row)}
				><svg
					viewBox="0 0 24 24"
					width="13"
					height="13"
					fill="none"
					stroke="currentColor"
					stroke-width="2.2"
					stroke-linecap="round"
					stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 3-6.7" /><path d="M3 4v5h5" /></svg
				></button
			>{/if}</span
	>
	{@render children()}
</div>
