<script lang="ts">
	import type {Color} from './panel.ts';
	import Row from './Row.svelte';
	import {usePanel} from './settings-panel.svelte.ts';

	let {item}: {item: Color} = $props();

	const panel = usePanel();
	// the colour is src/app/colors.ts's (it writes the setting), once the island is in
	const colors = $derived(panel.mounted ? (panel.views.colors ?? null) : null);
</script>

<Row {item} kind="color">
	<input type="color" id={item.color} value={colors ? panel.text(item.color) : item.value} oninput={event => colors?.input(item.color, event.currentTarget.value)} />
</Row>
