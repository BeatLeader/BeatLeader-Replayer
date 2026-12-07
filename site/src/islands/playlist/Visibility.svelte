<script lang="ts">
	import Icon from '#lib/Icon.svelte';
	import type {PlaylistPanel} from './playlist-panel.svelte.ts';

	let {panel}: {panel: PlaylistPanel} = $props();
</script>

{#if panel.header}<Icon name={panel.header.visibility.icon} />{` ${panel.header.visibility.label}`}{/if}
