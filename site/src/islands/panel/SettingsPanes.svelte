<svelte:options runes={true} />

<script lang="ts">
	import Items from './Items.svelte';
	import {usePanel} from './settings-panel.svelte.ts';

	const panel = usePanel();
</script>

{#each panel.tabs as tab}
	<section class={['settings-tab-pane', 'tab-pane', panel.tabActive(tab.id) && 'active']} data-tab={tab.id}>
		<Items items={tab.items} tab={tab.id} />
	</section>
{/each}
