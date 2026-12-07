<svelte:options runes={true} />

<script lang="ts">
	import Icon from '#lib/Icon.svelte';
	import {usePanel} from '../settings-panel.svelte.ts';

	const panel = usePanel();
</script>

<div class="buttonRow">
	<button type="button" id="mapViewLocal" class="settingButton" onclick={() => panel.views.openLocalMaps?.()}><Icon name="folder-open" /> My maps…</button>
</div>
